// SPDX-License-Identifier: MPL-2.0
//! Puts the messages of the parsers into Polish: by their key when they have one, else by their English text.

use rsz_addon::Language;
use rsz_text::Phrase;

use super::parsers::{faults, messages};
use super::terms::TERMS;

/// The places of a message with what stands there.
type Args<'t> = Vec<(&'static str, &'t str)>;

/// What a parser says, in the language. A message no text is known for stays as it is, in English.
///
/// `phrase` is what the parser gave beside the text (see `phrase` of [`rsz_text::Diagnostic`]). Without it the message is
/// recognised by its English text.
pub fn message(english: &str, phrase: Option<&Phrase>, language: Language) -> String {
    if language == Language::English {
        return english.to_owned();
    }
    by_key(phrase)
        .or_else(|| by_text(english))
        .unwrap_or_else(|| english.to_owned())
}

/// The keys of the messages with a Polish text, and the English texts they stand for.
pub fn message_keys() -> impl Iterator<Item = (&'static str, &'static str)> {
    messages().map(|said| (said.key, said.english))
}

fn by_key(phrase: Option<&Phrase>) -> Option<String> {
    let phrase = phrase?;
    if phrase.key.starts_with("addon.") {
        // those of rsz-addon have both languages there
        rsz_addon::template(phrase.key, Language::Polish)?;
        let message = rsz_addon::Message {
            key: phrase.key,
            arguments: phrase.args.clone(),
            inner: None,
        };
        return Some(message.text(Language::Polish));
    }
    let said = messages().find(|said| said.key == phrase.key)?;
    fill(said.polish, &|name| phrase.arg(name))
}

/// So many messages may stand within one another, so that no text can lead from one into the next without end.
const NESTED: u8 = 3;

fn by_text(english: &str) -> Option<String> {
    by_text_within(english, NESTED)
}

fn by_text_within(english: &str, nested: u8) -> Option<String> {
    let said = messages().map(|said| (said.english, said.polish));
    recognised(said, english, &|text| term_within(text, nested))
}

/// The Polish text of the template a text was made of.
fn recognised(
    templates: impl Iterator<Item = (&'static str, &'static str)>,
    english: &str,
    term: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut found: Vec<(usize, &str, Args<'_>)> = templates
        .filter_map(|(template, polish)| {
            let (args, letters) = arguments(template, english)?;
            Some((letters, polish, args))
        })
        .collect();
    // the more of the text a message has itself, the surer it is
    found.sort_by_key(|(letters, _, _)| std::cmp::Reverse(*letters));
    found.iter().find_map(|(_, polish, args)| {
        let arg = |name: &str| {
            args.iter()
                .find(|(known, _)| *known == name)
                .map(|(_, value)| *value)
        };
        fill_with(polish, &arg, term)
    })
}

/// The next place `{name}` of a text: what stands before it, its name, and what stands after it. A brace which isn't followed
/// by a name belongs to the text.
fn place(text: &str) -> Option<(&str, &str, &str)> {
    text.match_indices('{').find_map(|(at, _)| {
        let inner = &text[at + 1..];
        let end = inner.find('}')?;
        let name = &inner[..end];
        let is_name = name.starts_with(|letter: char| letter.is_ascii_lowercase());
        is_name.then(|| (&text[..at], name, &inner[end + 1..]))
    })
}

/// What stands in the places of the template when the text was made of it, and how many letters are the template's own.
fn arguments<'t>(template: &'static str, text: &'t str) -> Option<(Args<'t>, usize)> {
    let mut args = Vec::new();
    let Some((before, mut name, mut after)) = place(template) else {
        return (template == text).then_some((args, text.len()));
    };
    let mut rest = text.strip_prefix(before)?;
    let mut letters = before.len();
    while let Some((between, next, last)) = place(after) {
        let (value, behind) = rest.split_once(between)?;
        args.push((name, value));
        letters += between.len();
        (name, after, rest) = (next, last, behind);
    }
    args.push((name, rest.strip_suffix(after)?));
    Some((args, letters + after.len()))
}

/// Fills a Polish text. In it `{name}` is an argument as it is, `{name|one|few|many}` a number with the word which goes with
/// it, `<name>` an argument which is a term and has its own Polish text, and a part in `[[ ]]` is left out when it has a
/// term nobody has translated. `None` when such a term is outside of these, or an argument isn't there.
fn fill<'a>(polish: &str, arg: &dyn Fn(&str) -> Option<&'a str>) -> Option<String> {
    fill_with(polish, arg, &term)
}

fn fill_with<'a>(
    polish: &str,
    arg: &dyn Fn(&str) -> Option<&'a str>,
    term: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut out = String::with_capacity(polish.len() + 32);
    let mut rest = polish;
    while let Some((before, after)) = rest.split_once("[[") {
        let (inner, after) = after.split_once("]]")?;
        fill_part(before, arg, term, &mut out)?;
        let mut part = String::new();
        if fill_part(inner, arg, term, &mut part).is_some() {
            out.push_str(&part);
        }
        rest = after;
    }
    fill_part(rest, arg, term, &mut out)?;
    Some(out)
}

fn fill_part<'a>(
    part: &str,
    arg: &dyn Fn(&str) -> Option<&'a str>,
    term: &dyn Fn(&str) -> Option<String>,
    out: &mut String,
) -> Option<()> {
    let mut rest = part;
    while let Some(at) = rest.find(['{', '<']) {
        out.push_str(&rest[..at]);
        let is_term = rest[at..].starts_with('<');
        let inner = &rest[at + 1..];
        let end = inner.find(if is_term { '>' } else { '}' })?;
        let mut words = inner[..end].split('|');
        let value = arg(words.next()?)?;
        let forms: Vec<&str> = words.collect();
        if is_term {
            out.push_str(&term(value)?);
        } else {
            out.push_str(value);
            if let Some(form) = form_of(value, &forms) {
                out.push(' ');
                out.push_str(form);
            }
        }
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    Some(())
}

/// The Polish text of an argument which is a term, a message of its own within another one, or tells what is wrong with the thing the
/// message names. What is written in the files, in `` ` ` ``, stays as it is.
fn term(english: &str) -> Option<String> {
    term_within(english, NESTED)
}

fn term_within(english: &str, nested: u8) -> Option<String> {
    plain_term(english)
        .or_else(|| by_text_within(english, nested.checked_sub(1)?))
        .or_else(|| recognised(faults().copied(), english, &plain_term))
}

/// That of a term alone. What is written in the files, in `` ` ` ``, stays as it is.
fn plain_term(english: &str) -> Option<String> {
    if let Some((_, polish)) = TERMS.iter().find(|(known, _)| *known == english) {
        return Some((*polish).to_owned());
    }
    let is_code = english.len() > 2 && english.matches('`').count() == 2;
    (is_code && english.starts_with('`') && english.ends_with('`')).then(|| english.to_owned())
}

/// The word which goes with a number. Three forms are Polish ones (1, 2 to 4, the others), two are English ones.
fn form_of<'f>(number: &str, forms: &[&'f str]) -> Option<&'f str> {
    let number: u64 = number.parse().unwrap_or(0);
    let is_few = matches!(number % 10, 2..=4) && !matches!(number % 100, 12..=14);
    match forms {
        [one, _, _] if number == 1 => Some(one),
        [_, few, _] if is_few => Some(few),
        [_, _, many] => Some(many),
        [one, _] if number == 1 => Some(one),
        [_, many] => Some(many),
        _ => None,
    }
}

/// A text with a number, `{n|plik|pliki|plików}`.
pub(crate) fn counted(template: &str, number: u64) -> String {
    let number = number.to_string();
    let filled = fill(template, &|name| (name == "n").then_some(&*number));
    filled.unwrap_or(number)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use proptest::prelude::*;
    use rsz_text::Message;

    use super::*;

    fn polish(english: &str) -> String {
        message(english, None, Language::Polish)
    }

    #[test]
    fn a_message_is_known_by_its_key_and_by_its_text() {
        let said = Message::new(
            "text.not-a-value",
            "expected {expected} for {what}, found \"{found}\"",
        )
        .with("expected", "a number")
        .with("what", "a rotation")
        .with("found", "none");
        let expected = "oczekiwano liczby (obrót), a jest „none”";
        assert_eq!(
            message("whatever", Some(said.phrase()), Language::Polish),
            expected
        );
        assert_eq!(polish(&said.to_string()), expected);
        assert_eq!(
            message(&said.to_string(), None, Language::English),
            said.to_string()
        );
        // the found text may have anything in it
        assert_eq!(
            polish("expected a number for a rotation, found \"a\", found \"b\""),
            "oczekiwano liczby (obrót), a jest „a\", found \"b”"
        );
        // a term which isn't known is left out where the text can do without it, else all stays English
        assert_eq!(
            polish("expected a number for the unheard-of, found \"a\""),
            "oczekiwano liczby, a jest „a”"
        );
        let unknown = "expected a dragon for a rotation, found \"a\"";
        assert_eq!(polish(unknown), unknown);
        assert_eq!(polish("nothing known"), "nothing known");
        // a key without a text is recognised by its words
        let other = Message::new("other.key", "the include has no \"end\"");
        assert_ne!(
            message(&other.to_string(), Some(other.phrase()), Language::Polish),
            other.to_string()
        );
    }

    #[test]
    fn numbers_have_the_words_which_go_with_them() {
        let of = |count: &str| {
            polish(&format!(
                "submodel \"wall\": {count} of 200 triangles have no area and are left out"
            ))
        };
        assert_eq!(
            of("1"),
            "submodel „wall”: 1 trójkąt nie ma pola i został pominięty (z 200)"
        );
        assert_eq!(
            of("2"),
            "submodel „wall”: 2 trójkąty nie mają pola i zostały pominięte (z 200)"
        );
        assert_eq!(
            of("5"),
            "submodel „wall”: 5 trójkątów nie ma pola i zostało pominiętych (z 200)"
        );
        let forms = ["one", "few", "many"];
        for (number, form) in [
            (0, "many"),
            (1, "one"),
            (4, "few"),
            (11, "many"),
            (12, "many"),
            (14, "many"),
            (21, "many"),
            (22, "few"),
            (101, "many"),
            (112, "many"),
            (124, "few"),
        ] {
            assert_eq!(form_of(&number.to_string(), &forms), Some(form), "{number}");
        }
        assert_eq!(counted("{n|file|files}", 1), "1 file");
        assert_eq!(counted("{n|file|files}", 2), "2 files");
    }

    #[test]
    fn the_surest_message_wins() {
        assert_eq!(
            polish("submodel \"a\" (and 6 more): has tangents which aren't numbers"),
            "submodel „a” (i jeszcze 6): styczne nie są liczbami"
        );
        assert_eq!(
            polish("submodel \"a\": scaled by its transform"),
            "submodel „a”: przekształcenie zmienia jego skalę"
        );
        assert_eq!(
            polish("Engine: fcfuh is unknown here; is it fcfuH?"),
            "Engine: fcfuh: nieznany klucz; może chodzi o fcfuH?"
        );
        assert_eq!(
            polish("Engine: fcfuh is unknown here"),
            "Engine: fcfuh: nieznany klucz"
        );
    }

    /// What is said of an entry of a scenery or of a catenary file is a message behind a name.
    #[test]
    fn a_message_within_another_is_put_into_polish_too() {
        for (english, expected) in [
            (
                "road \"ul\": \"1:2\" isn't a bus bay, it is left out",
                "droga „ul”: „1:2” nie jest opisem zatoki autobusowej, pominięto",
            ),
            (
                "road \"ul\": expected a number for the texture, found \"a\"",
                "droga „ul”: oczekiwano liczby, a jest „a”",
            ),
            (
                "Bad catenary file \"a.cat\", suspension \"12\": \"at\" needs three numbers",
                "Błąd w pliku sieci trakcyjnej „a.cat”, wpis „12”: „at” wymaga trzech liczb",
            ),
            (
                "Bad catenary file \"a.cat\": missing \"endchain\"",
                "Błąd w pliku sieci trakcyjnej „a.cat”: brakuje „endchain”",
            ),
            (
                "the luminaire \"L\" is drawn as a box: its model has no part \"on\"",
                "oprawa „L” jest rysowana jako pudełko: jej model nie ma części „on”",
            ),
        ] {
            assert_eq!(polish(english), expected);
        }
        // one whose reason isn't known stays English as a whole
        let unknown = "road \"ul\": has gone away";
        assert_eq!(polish(unknown), unknown);
    }

    /// What `rsz-track` really says of a road is in the table, and what it says of a catenary file in one piece.
    #[test]
    fn what_is_wrong_with_a_road_and_a_catenary_file_is_told_in_polish() {
        let words = "0 0 0 0 0 0 0 0 0 9 0 0 lanes 0 0 busbay x bridge x barrier x nonsense";
        let words: Vec<String> = words.split(' ').map(str::to_owned).collect();
        let (_, mut said) = rsz_track::road::RoadDefinition::read(&words, rsz_core::glam::DVec3::ZERO);
        assert!(said.len() >= 4, "{said:?}");
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rsz-track/src/catenary");
        let own = said.len();
        for file in [
            "read.rs",
            "read/chain.rs",
            "read/earthing.rs",
            "read/electric.rs",
            "read/suspension.rs",
        ] {
            let source = std::fs::read_to_string(folder.join(file)).expect("it is there");
            for call in ["self.fail(\"", "source.fault(\"\", \""] {
                for (at, _) in source.match_indices(call) {
                    let text = &source[at + call.len()..];
                    let end = text.replace("\\\"", "__").find('"').expect("it is closed");
                    said.push(text[..end].replace("\\\"", "\""));
                }
            }
        }
        assert!(said.len() > own + 20, "{said:?}");
        said.extend(
            [
                "unknown environment \"sea\", flat is taken",
                "there is no lane \"f9\"",
                "there is no lane 7 leading in",
                "lanes \"f1\" and \"b2\" aren't neighbours",
                "there are 5 arms, expected 2 to 4",
                "Catenary: unknown network type \"x\", can't open file \"tractions/x.txt\"",
            ]
            .map(str::to_owned),
        );
        let lacking: Vec<_> = said
            .iter()
            .filter(|english| polish(english) == **english)
            .collect();
        assert!(lacking.is_empty(), "{lacking:#?}");
    }

    /// Every template can be filled with what it asks for, and is recognised.
    #[test]
    fn the_table_is_whole() {
        for (number, said) in messages().enumerate() {
            let is_first = messages().position(|other| other.key == said.key) == Some(number);
            assert!(is_first, "{} is there twice", said.key);
            let mut names = Vec::new();
            let mut rest = said.english;
            while let Some((_, name, after)) = place(rest) {
                names.push(name);
                rest = after;
            }
            // a number fits every place, but not that of a term
            let polish_of = |term: &'static str| {
                let is_term = |name: &str| said.polish.contains(&format!("<{name}>"));
                fill(said.polish, &|name| {
                    let value = if is_term(name) { term } else { "7" };
                    names.contains(&name).then_some(value)
                })
            };
            let filled = polish_of("a number");
            assert!(filled.is_some(), "{}: a place isn't there in English", said.key);
            let filled = filled.unwrap_or_default();
            assert!(!filled.contains(['{', '<', '[']) || said.english.contains(['{', '[']));
            let english = names.iter().fold(said.english.to_owned(), |text, name| {
                text.replace(&format!("{{{name}}}"), "a number")
            });
            assert_ne!(polish(&english), english, "{} isn't recognised", said.key);
        }
        for (number, (term, polish)) in TERMS.iter().enumerate() {
            assert_eq!(
                TERMS.iter().position(|(other, _)| other == term),
                Some(number),
                "{term}"
            );
            assert!(!polish.is_empty(), "{term}");
        }
    }

    /// The messages with a key in the sources of the parsers.
    fn keyed(source: &str) -> Vec<(String, String)> {
        // tests have messages of their own
        let source = source.split("#[cfg(test)]").next().unwrap_or_default();
        let text = |from: &str| {
            let start = from.find('"')? + 1;
            let mut letters = from[start..].chars();
            let mut text = String::new();
            while let Some(letter) = letters.next() {
                match letter {
                    '"' => return Some(text),
                    '\\' => text.extend(letters.next()),
                    other => text.push(other),
                }
            }
            None
        };
        let mut found = Vec::new();
        for (at, call) in source.match_indices("Message::new(") {
            let after = &source[at + call.len()..];
            let inner = after.trim_start();
            let Some(key) = text(inner).filter(|_| inner.starts_with('"')) else {
                continue;
            };
            let behind = &inner[key.len() + 2..];
            let behind = behind.trim_start_matches([',', ' ', '\n', '\r']);
            let english = if behind.starts_with('"') {
                text(behind)
            } else {
                // `let english = "...";` just before it
                let before = source[..at].rfind("let english =");
                before.and_then(|start| text(&source[start..]))
            };
            found.extend(english.map(|english| (key, english)));
        }
        found
    }

    #[test]
    fn every_message_with_a_key_has_a_polish_text() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        // those which have no keys yet are here too: the first one they get has to be in the table
        let parsers = [
            "rsz-text",
            "rsz-vehicle-def",
            "rsz-scenery",
            "rsz-model",
            "rsz-texture",
            "rsz-events",
            "rsz-track",
        ];
        let mut folders = parsers.map(|name| crates.join(name).join("src")).to_vec();
        let mut count = 0;
        let mut lacking = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap_or_default();
                for (key, english) in keyed(&source) {
                    count += 1;
                    match messages().find(|said| said.key == key) {
                        Some(said) if said.english == english => {}
                        Some(said) => lacking.push(format!("{key}: {english:?} isn't {:?}", said.english)),
                        None => lacking.push(format!("{key}: {english:?} isn't in src/texts/parsers.rs")),
                    }
                }
            }
        }
        assert!(lacking.is_empty(), "{lacking:#?}");
        assert!(count > 35, "only {count} were found");
    }

    /// The texts in quotes of a source, without its tests and comments; `7` stands in each place.
    fn quoted(source: &str) -> Vec<String> {
        let source = source.split("#[cfg(test)]").next().unwrap_or_default();
        let lines = source.lines().filter(|line| !line.trim_start().starts_with("//"));
        let source = lines.collect::<Vec<_>>().join("\n").replace("'\"'", "' '");
        let mut found = Vec::new();
        let mut letters = source.chars().peekable();
        while let Some(letter) = letters.next() {
            if letter != '"' {
                continue;
            }
            let mut text = String::new();
            while let Some(letter) = letters.next().filter(|letter| *letter != '"') {
                match letter {
                    '\\' => text.extend(letters.next()),
                    '{' => {
                        letters.by_ref().find(|letter| *letter == '}');
                        text.push('7');
                    }
                    other => text.push(other),
                }
            }
            found.push(text);
        }
        found
    }

    #[test]
    fn what_is_wrong_with_lines_roads_and_poles_is_told_in_polish() {
        let sources = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("rsz-track/src");
        let files = [
            "catenary/read.rs",
            "catenary/read/chain.rs",
            "catenary/read/earthing.rs",
            "catenary/read/electric.rs",
            "catenary/read/suspension.rs",
            "catenary/powerline/line.rs",
            "catenary/powerline/pole.rs",
            "road/junction.rs",
            "road/places.rs",
            "road/point.rs",
            "road/read.rs",
        ];
        // parts of messages, which are whole in others
        let parts = [
            "Bad catenary file \"7\"",
            ", suspension \"7\"",
            ": 7",
            "unexpected token \"7\" in 7",
            "a chain",
            "a gantry",
            "an anchor",
            "an earthing",
            "a disconnector",
            "a substation",
        ];
        let mut count = 0;
        let mut lacking = Vec::new();
        for file in files {
            let source = std::fs::read_to_string(sources.join(file)).expect("a source");
            for text in quoted(&source) {
                if !text.contains(' ') || parts.contains(&&*text) {
                    continue;
                }
                count += 1;
                // what is missing or expected is a term
                let known = |text: &str| term(text).or_else(|| by_text(text)).is_some();
                if !known(&text) && !known(&text.replace('7', "a side")) {
                    lacking.push(format!("{file}: {text}"));
                }
            }
        }
        assert!(lacking.is_empty(), "{lacking:#?}");
        assert!(count > 150, "only {count} were found");
    }

    #[test]
    fn a_fault_within_a_message_has_its_own_polish_text() {
        let told = [
            (
                "Bad catenary file \"a.cat\", suspension \"12\": \"lean\" needs one number of degrees, up to 10",
                "Błąd w pliku sieci trakcyjnej „a.cat”, wpis „12”: „lean” wymaga jednej liczby stopni, najwyżej 10",
            ),
            (
                "road \"ul\": \"left:x\" isn't a bus bay, it is left out",
                "droga „ul”: „left:x” nie jest opisem zatoki autobusowej, pominięto",
            ),
            (
                "road \"none\": expected a number for the width of a lane, found \"wide\"",
                "droga „none”: oczekiwano liczby (szerokość pasa ruchu), a jest „wide”",
            ),
            (
                "powerpole \"p1\": the lattice tower B2 takes no fitting, no lamp and no depth: it has its own arms and foundations",
                "słup „p1”: słup kratowy B2 nie przyjmuje osprzętu, lampy ani głębokości: ma własne poprzeczniki i fundamenty",
            ),
            (
                "anchor \"k\" is on the pole of suspension \"3\", which isn't in the file or has no pole (file \"b.cat\")",
                "kotwienie „k” jest na słupie podwieszenia „3”, którego nie ma w pliku „b.cat” albo które nie ma słupa",
            ),
            // nobody has translated it, so it stays whole
            ("road \"ul\": something new", "road \"ul\": something new"),
        ];
        for (english, expected) in told {
            assert_eq!(polish(english), expected);
        }
        // faults within faults end at once
        let deep = "road \"a\": ".repeat(20_000);
        assert_eq!(polish(&deep), deep);
    }

    #[test]
    fn a_fault_has_the_places_of_its_english_text() {
        for (number, (english, polish)) in faults().enumerate() {
            let same = faults().position(|(other, _)| other == english);
            assert_eq!(same, Some(number), "{english}");
            let mut names = Vec::new();
            let mut rest = *english;
            while let Some((_, name, after)) = place(rest) {
                names.push(name);
                rest = after;
            }
            let filled = fill_with(polish, &|name| names.contains(&name).then_some("7"), &|_| {
                Some("7".to_owned())
            });
            assert!(filled.is_some_and(|text| !text.contains(['{', '<'])), "{english}");
        }
    }

    proptest! {
        #[test]
        fn any_text_can_be_a_message(text in "\\PC{0,60}", found in "\\PC{0,20}") {
            polish(&text);
            let known = polish(&format!("unknown word \"{found}\" in the condition of an event"));
            prop_assert!(known.contains(&*found) && known.contains("warunku"));
        }
    }
}
