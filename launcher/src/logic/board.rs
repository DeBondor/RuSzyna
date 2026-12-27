// SPDX-License-Identifier: MPL-2.0
//! The board of departures: every duty with the words a player looks for, in the order of the lines and the hours.
//!
//! What sceneries say about their trains was written by many people over twenty years. Some have a timetable, some only a sentence. The
//! titles are taken from wherever they are.

use std::collections::{HashMap, HashSet};

use rsz_launcher_core::launcher::{Duty, DutyKind, SceneryRow};
use rsz_launcher_core::library::LocalText;
use rsz_launcher_core::text::{Language, plain};

use crate::logic::drive::scenery_title;

/// A duty with its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The duty.
    pub duty: Duty,
    /// From where to where, or what is to be done.
    pub title: String,
    /// The kind and the number of the train, as `TMS 552111`.
    pub number: Option<String>,
    /// The name of its line, under which it stands.
    pub line: String,
    /// What it is searched by.
    words: String,
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// The name of a line, over its duties.
    Line(String),
    /// A duty: its place in [`Board::entries`].
    Duty(usize),
    /// A scenery without a duty: its place in [`Board::sceneries`].
    Scenery(usize),
}

/// Everything there is to drive.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    /// The duties: those meant for a player, and trains which the game would drive but gives away.
    pub entries: Vec<Entry>,
    /// Sceneries nobody wrote a duty for. One can look around, or take one of their trains.
    pub sceneries: Vec<SceneryRow>,
}

/// Which duties are shown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// Words which all have to be there.
    pub words: String,
    /// Only this kind.
    pub kind: Option<DutyKind>,
}

/// How names of stations are written: the texts of the authors have the marks which the names of files and tracks can't have.
#[derive(Debug, Default)]
struct Spelling(HashMap<String, String>);

/// The words of a text, without what stands around them.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|letter: char| !letter.is_alphabetic())
        .filter(|word| !word.is_empty())
}

impl Spelling {
    fn of<'t>(texts: impl Iterator<Item = &'t str>) -> Self {
        let mut known = HashMap::new();
        for word in texts.flat_map(words) {
            let is_name = word.chars().next().is_some_and(char::is_uppercase)
                && word.chars().skip(1).all(char::is_lowercase);
            // "Towarową" and "Dębicę" are what becomes of a name in a sentence
            let declined = word.ends_with(['ą', 'ę']);
            if is_name && !declined && !word.is_ascii() {
                known.entry(plain(word)).or_insert_with(|| word.to_owned());
            }
        }
        Self(known)
    }

    /// A name as it is written on a sign: `SANDOMIERZ` as `Sandomierz`, `Wilis` as `Wiliś`, and nothing of the workings of a station.
    fn station(&self, name: &str) -> String {
        const WORKINGS: [&str; 6] = ["po", "podg", "gt", "pzs", "mij", "bis"];

        let mut parts: Vec<String> = Vec::new();
        for part in name.split_whitespace() {
            if !parts.is_empty() && WORKINGS.contains(&&*part.trim_end_matches('.').to_lowercase()) {
                continue;
            }
            let shouts = !part.chars().any(char::is_lowercase);
            let part = if shouts && part.chars().count() > 2 {
                let mut letters = part.chars();
                let first = letters.next().into_iter();
                first.chain(letters.flat_map(char::to_lowercase)).collect()
            } else {
                part.to_owned()
            };
            parts.push(match self.0.get(&plain(&part)) {
                Some(known) if part.is_ascii() => known.clone(),
                _ => part,
            });
        }
        parts.join(" ")
    }
}

/// Splits a text at spaces, with what is a dash between two names standing alone.
fn tokens(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// Whether a word of a sentence can belong to the name of a station.
fn is_named(word: &str) -> bool {
    let word = word.trim_start_matches(['(', '"', '„']);
    word.chars().next().is_some_and(char::is_uppercase) && !word.chars().any(|letter| letter.is_ascii_digit())
}

/// Whether a sentence or a part of it ends after a word. `Śl.` and the like are shortened.
fn ends(word: &str) -> bool {
    const SHORT: [&str; 7] = ["Śl.", "Maz.", "Wlkp.", "Gł.", "Tow.", "Os.", "Zach."];
    word.ends_with([',', ';', ':', ')', '!']) || (word.ends_with('.') && !SHORT.contains(&word))
}

/// The most words of the name of a station.
const LONGEST: usize = 4;

/// The name which begins at a place, and the place after it.
fn name_from(tokens: &[&str], mut at: usize) -> Option<(String, usize)> {
    let mut name: Vec<&str> = Vec::new();
    while let Some(word) = tokens.get(at).filter(|word| is_named(word)) {
        name.push(word.trim_matches(['(', ')', ',', ';', ':', '!', '"', '„', '”']));
        at += 1;
        if ends(word) {
            if let Some(last) = name.last_mut() {
                *last = last.strip_suffix('.').unwrap_or(last);
            }
            break;
        }
        if name.len() == LONGEST {
            break;
        }
    }
    (!name.is_empty()).then(|| (name.join(" "), at))
}

/// The name which ends before a place.
fn name_until(tokens: &[&str], end: usize) -> Option<String> {
    let mut from = end;
    while from > 0 && end - from < LONGEST {
        let word = tokens[from - 1];
        if !is_named(word) || (from < end && ends(word)) {
            break;
        }
        from -= 1;
    }
    // the first word of a sentence and the kind of a train are written large as well
    while from < end {
        let word = tokens[from];
        let is_code = word.len() > 1 && word.chars().all(char::is_uppercase);
        let begins = from == 0 || tokens.get(from - 1).is_some_and(|before| before.ends_with('.'));
        let is_common = ["Pociąg", "Prowadzimy", "Towarowy", "Osobowy", "Skład", "Relacja"].contains(&word);
        if is_code || (begins && is_common) {
            from += 1;
        } else {
            break;
        }
    }
    (from < end).then(|| tokens[from..end].join(" "))
}

/// From where to where, as a sentence says it.
fn journey(text: &str, spelling: &Spelling) -> Option<String> {
    let all = tokens(text);
    let dash = |word: &str| matches!(word, "-" | "–" | "—");
    // "relacji Częstochowa Osobowa - Lubliniec", "TMS 552111 Janiszew Towarowy – Wiliś"
    for (at, _) in all.iter().enumerate().filter(|(_, word)| dash(word)) {
        if let (Some(from), Some((to, _))) = (name_until(&all, at), name_from(&all, at + 1)) {
            return Some(between(&spelling.station(&from), &spelling.station(&to)));
        }
    }
    // "ze stacji Wolica do stacji Sandomierz", "z Dębicy do Sandomierza"
    for at in 0..all.len() {
        if !matches!(all[at], "z" | "ze" | "Z" | "Ze") {
            continue;
        }
        let of_station = |at: usize| all.get(at).is_some_and(|word| *word == "stacji");
        let first = at + 1 + usize::from(of_station(at + 1));
        let Some((from, next)) = name_from(&all, first) else {
            continue;
        };
        if all.get(next) != Some(&"do") {
            continue;
        }
        let second = next + 1 + usize::from(of_station(next + 1));
        let Some((to, _)) = name_from(&all, second) else {
            continue;
        };
        // after "stacji" the names stand as they are; else they are declined, and read well only in a sentence
        return Some(if first > at + 1 && second > next + 1 {
            between(&spelling.station(&from), &spelling.station(&to))
        } else {
            let with = if all[at].eq_ignore_ascii_case("ze") {
                "Ze"
            } else {
                "Z"
            };
            format!("{with} {from} do {to}")
        });
    }
    None
}

/// Shunting, as a sentence says it: `Manewry na stacji Bałtyk Towarowy`.
fn shunting(text: &str) -> Option<String> {
    let all = tokens(text);
    let at = all.iter().position(|word| plain(word).starts_with("manew"))?;
    let station = all.iter().skip(at).position(|word| *word == "stacji")? + at;
    // what is a long way off belongs to another sentence
    if station > at + 3 {
        return None;
    }
    let (name, _) = name_from(&all, station + 1)?;
    Some(format!("Manewry na stacji {name}"))
}

/// The title of a train which goes from one place to another.
fn between(from: &str, to: &str) -> String {
    if from == to || to.is_empty() {
        from.to_owned()
    } else {
        format!("{from} – {to}")
    }
}

/// The kind and the number of a train, as a text says it: `TMS 552111`, `ROJ23165`.
fn number_in(text: &str) -> Option<String> {
    let all = tokens(text);
    for (at, word) in all.iter().enumerate() {
        let word = word.trim_matches(|letter: char| !letter.is_alphanumeric());
        let letters: String = word.chars().take_while(char::is_ascii_alphabetic).collect();
        if !(2..=5).contains(&letters.len())
            || !letters.starts_with(|letter: char| letter.is_ascii_uppercase())
        {
            continue;
        }
        let shouts = letters.chars().filter(char::is_ascii_uppercase).count() >= 2;
        let digits = |text: &str| {
            let end = text
                .find(|letter: char| !(letter.is_ascii_digit() || letter == '/'))
                .unwrap_or(text.len());
            let digits = text[..end].trim_end_matches('/').to_owned();
            // three figures are a locomotive; five or more are a train
            (digits.chars().filter(char::is_ascii_digit).count() >= 4).then_some(digits)
        };
        let rest = &word[letters.len()..];
        let found = if rest.is_empty() {
            all.get(at + 1).and_then(|next| digits(next))
        } else {
            digits(rest).filter(|digits| digits.len() == rest.len())
        };
        if let Some(found) = found.filter(|_| shouts) {
            return Some(format!("{letters} {found}"));
        }
    }
    None
}

/// `TMS552111` as `TMS 552111`, and `R-61108` as it is.
fn spaced(number: &str) -> String {
    let split = number.find(|letter: char| letter.is_ascii_digit()).unwrap_or(0);
    let (letters, digits) = number.split_at(split);
    if !letters.is_empty() && letters.chars().all(char::is_alphabetic) {
        format!("{letters} {digits}")
    } else {
        number.to_owned()
    }
}

/// A title without the signs of a file: `l61+l144_towarowy` stays, but `Zwierzyniec - Towarowy` gets its dash.
fn tidy(title: &str) -> String {
    let title = title.replace('_', " ").replace(" - ", " – ");
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What an author wrote, in one language or in any.
fn written(text: &LocalText, language: Language) -> String {
    text.text(language).trim().to_owned()
}

impl Entry {
    fn new(mut duty: Duty, spelling: &Spelling, language: Language) -> Self {
        duty.name = spelling.station(&duty.name);
        let about = written(&duty.about, language);
        let route = duty
            .route
            .as_ref()
            .map(|(from, to)| between(&spelling.station(from), &spelling.station(to)));
        let scenery = tidy(&scenery_title(&duty.scenery, &duty.title, language));
        // the beginning of a text says what it is about; later come the instructions
        let beginning: String = about.chars().take(600).collect();
        let title = route
            .or_else(|| journey(&beginning, spelling))
            .or_else(|| shunting(&beginning))
            .unwrap_or_else(|| scenery.clone());
        let number = match &duty.number {
            Some(number)
                if number.starts_with(|letter: char| letter.is_ascii_digit())
                    && !duty.category.is_empty() =>
            {
                Some(format!("{} {number}", duty.category))
            }
            Some(number) => Some(spaced(number)),
            None => number_in(&beginning),
        };
        let line = tidy(duty.line.text(language));
        let line = if line.is_empty() { scenery.clone() } else { line };
        let vehicles: HashSet<&str> = duty.cars.iter().map(|car| &*car.model).collect();
        let mut searched = plain(
            &[
                &*title,
                number.as_deref().unwrap_or(""),
                &duty.name,
                &line,
                &scenery,
            ]
            .join(" "),
        );
        for more in [&duty.series, &duty.scenery]
            .into_iter()
            .map(|text| &**text)
            .chain(vehicles)
        {
            searched.push(' ');
            searched.push_str(&plain(more));
        }
        // a number is found with and without its space
        if let Some(number) = &number {
            searched.push(' ');
            searched.push_str(&plain(&number.replace(' ', "")));
        }
        Self {
            duty,
            title,
            number,
            line,
            words: searched,
        }
    }

    /// When it leaves.
    pub fn time(&self) -> Option<String> {
        let (hour, minute) = self.duty.departs?;
        Some(crate::format::clock(hour.into(), minute.into()))
    }

    /// What is seen of it.
    pub fn sight(&self) -> crate::stage::Sight<'_> {
        let duty = &self.duty;
        crate::stage::Sight {
            cars: &duty.cars,
            led: duty.led,
            series: &duty.series,
            kind: duty.kind,
            wires: duty.wires,
            seed: &duty.scenery,
        }
    }

    /// All its vehicles belong together, as those of a multiple unit.
    pub fn is_unit(&self) -> bool {
        let led = self.duty.cars.get(self.duty.led);
        led.is_some_and(|led| {
            self.duty
                .cars
                .iter()
                .all(|car| car.folder.eq_ignore_ascii_case(&led.folder))
        })
    }
}

impl Board {
    /// Makes the board of what the launcher found.
    pub fn new(duties: Vec<Duty>, sceneries: Vec<SceneryRow>, language: Language) -> Self {
        let texts = duties
            .iter()
            .flat_map(|duty| [&duty.about, &duty.line, &duty.title]);
        let texts: Vec<String> = texts.map(|text| written(text, language)).collect();
        let spelling = Spelling::of(texts.iter().map(|text| &**text));
        let mut entries: Vec<Entry> = duties
            .into_iter()
            .map(|duty| Entry::new(duty, &spelling, language))
            .collect();
        // the lines in the order of their names, the hours below each other, and what has no hour at the end
        entries.sort_by_cached_key(|entry| {
            let time = entry.duty.departs;
            (
                plain(&entry.line),
                time.is_none(),
                time,
                plain(&entry.title),
                entry.duty.train.lines,
            )
        });
        let with_duty: HashSet<&str> = entries
            .iter()
            .filter(|entry| !entry.duty.automatic)
            .map(|entry| &*entry.duty.scenery)
            .collect();
        let sceneries = sceneries
            .into_iter()
            .filter(|row| !with_duty.contains(&*row.file))
            .collect();
        Self { entries, sceneries }
    }

    /// The rows which are shown.
    pub fn rows(&self, filter: &Filter, language: Language) -> Vec<Row> {
        let wanted: Vec<String> = plain(&filter.words)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mut rows = Vec::new();
        let mut line: Option<&str> = None;
        for (place, entry) in self.entries.iter().enumerate() {
            let fits = !entry.duty.automatic
                && filter.kind.is_none_or(|kind| entry.duty.kind == kind)
                && wanted.iter().all(|word| entry.words.contains(word));
            if !fits {
                continue;
            }
            if line != Some(&*entry.line) {
                line = Some(&entry.line);
                rows.push(Row::Line(entry.line.clone()));
            }
            rows.push(Row::Duty(place));
        }
        if filter.kind.is_none() {
            let mut line: Option<String> = None;
            for (place, row) in self.sceneries.iter().enumerate() {
                let title = scenery_title(&row.file, &row.title, language);
                let words = plain(&format!("{title} {} {}", row.category.text(language), row.file));
                if !wanted.iter().all(|word| words.contains(word)) {
                    continue;
                }
                if line.is_none() {
                    line = Some(String::new());
                    // an empty name is that of the sceneries without a duty
                    rows.push(Row::Line(String::new()));
                }
                rows.push(Row::Scenery(place));
            }
        }
        rows
    }

    /// The place of the duty which is written there.
    pub fn find(&self, train: &rsz_launcher_core::train::TrainPlace) -> Option<usize> {
        self.entries.iter().position(|entry| entry.duty.train == *train)
    }

    /// The trains of a scenery the game drives by itself, which one can take over as well.
    pub fn others(&self, scenery: &str) -> Vec<usize> {
        let entries = self.entries.iter().enumerate();
        entries
            .filter(|(_, entry)| entry.duty.automatic && entry.duty.scenery == scenery)
            .map(|(place, _)| place)
            .collect()
    }

    /// The next departures after a time of the day, each to somewhere else, for the first page.
    pub fn next(&self, now: (u8, u8), most: usize) -> Vec<usize> {
        let minutes = |(hour, minute): (u8, u8)| i32::from(hour) * 60 + i32::from(minute);
        let mut waiting: Vec<(i32, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| !entry.duty.automatic && entry.duty.route.is_some())
            .filter_map(|(place, entry)| {
                let wait = (minutes(entry.duty.departs?) - minutes(now)).rem_euclid(24 * 60);
                Some((wait, place))
            })
            .collect();
        waiting.sort_unstable();
        let mut seen = HashSet::new();
        waiting
            .into_iter()
            .filter(|(_, place)| seen.insert(&*self.entries[*place].title))
            .map(|(_, place)| place)
            .take(most)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_launcher_core::train::TrainPlace;

    use super::*;

    fn duty(about: &str) -> Duty {
        Duty {
            scenery: "x.scn".to_owned(),
            title: LocalText::plain("Zwierzyniec - Towarowy"),
            line: LocalText::plain("Całkowo"),
            about: LocalText::plain(about),
            ..Duty::default()
        }
    }

    fn titled(about: &str) -> (String, Option<String>) {
        let texts = ["Wiliś", about];
        let entry = Entry::new(duty(about), &Spelling::of(texts.into_iter()), Language::Polish);
        (entry.title, entry.number)
    }

    #[test]
    fn a_sentence_becomes_a_title() {
        for (about, title, number) in [
            (
                "Prowadzimy pociąg osobowy ROP 55309 Janiszew - Wiliś.",
                "Janiszew – Wiliś",
                Some("ROP 55309"),
            ),
            (
                "Prowadzimy próżny pociąg towarowy TMS 552141 Janiszew Towarowy - Orzechowo Kopalnia i ładowny z powrotem.",
                "Janiszew Towarowy – Orzechowo Kopalnia",
                Some("TMS 552141"),
            ),
            (
                "Pociąg osobowy relacji Częstochowa Osobowa - Wieluń Dąbrowa. Zatrzymujemy się wszędzie.",
                "Częstochowa Osobowa – Wieluń Dąbrowa",
                None,
            ),
            (
                "Prowadzimy pociąg TLK 62104 ze stacji Wolica do stacji Sandomierz z postojami na stacjach.",
                "Wolica – Sandomierz",
                Some("TLK 62104"),
            ),
            (
                "Prowadzimy pociąg osobowy ROJ23165 z Dębicy do Turowa, oraz pociąg powrotny ROJ32166.",
                "Z Dębicy do Turowa",
                Some("ROJ 23165"),
            ),
            (
                "Wykonujemy manewry na stacji Bałtyk Miasto. Zadanie polega na odstawieniu wagonów.",
                "Manewry na stacji Bałtyk Miasto",
                None,
            ),
            (
                "Po uruchomieniu włączyć radio: SHIFT+1.",
                "Zwierzyniec – Towarowy",
                None,
            ),
            ("", "Zwierzyniec – Towarowy", None),
            (
                "Służbę rozpoczynamy w Lublińcu na ET22-593.",
                "Zwierzyniec – Towarowy",
                None,
            ),
        ] {
            assert_eq!(
                titled(about),
                (title.to_owned(), number.map(str::to_owned)),
                "{about}"
            );
        }
    }

    #[test]
    fn stations_are_written_as_on_a_sign() {
        let spelling = Spelling::of(["Jedziemy z Bałtyku. Dębica, Wiliś i Bałtyk Główny"].into_iter());
        for (name, sign) in [
            ("DEBICA", "Dębica"),
            ("Wilis", "Wiliś"),
            ("Baltyk Glowny", "Bałtyk Główny"),
            ("Baltyk Plaza po", "Bałtyk Plaza"),
            ("Grabówek Lachy podg", "Grabówek Lachy"),
            ("Po", "Po"),
            ("Wolica Towarowa", "Wolica Towarowa"),
        ] {
            assert_eq!(spelling.station(name), sign);
        }
    }

    fn at(line: &str, title: &str, departs: Option<(u8, u8)>, lines: u32) -> Duty {
        Duty {
            scenery: format!("{title}.scn"),
            line: LocalText::plain(line),
            title: LocalText::plain(title),
            route: Some((title.to_owned(), "B".to_owned())),
            departs,
            train: TrainPlace {
                file: "a.scn".to_owned(),
                lines: (lines, lines),
            },
            ..Duty::default()
        }
    }

    #[test]
    fn the_board_is_in_the_order_of_lines_and_hours() {
        let automatic = Duty {
            automatic: true,
            ..at("Alfa", "Game", Some((1, 0)), 9)
        };
        let board = Board::new(
            vec![
                at("Beta", "Late", Some((20, 0)), 1),
                at("Alfa", "Never", None, 2),
                at("Beta", "Early", Some((5, 10)), 3),
                automatic,
            ],
            vec![
                SceneryRow {
                    file: "Late.scn".to_owned(),
                    ..SceneryRow::default()
                },
                SceneryRow {
                    file: "quiet.scn".to_owned(),
                    ..SceneryRow::default()
                },
            ],
            Language::Polish,
        );
        let name = |row: &Row| match row {
            Row::Line(name) => format!("# {name}"),
            Row::Duty(place) => board.entries[*place].title.clone(),
            Row::Scenery(place) => board.sceneries[*place].file.clone(),
        };
        let shown = |filter: &Filter| {
            board
                .rows(filter, Language::Polish)
                .iter()
                .map(name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown(&Filter::default()),
            [
                "# Alfa",
                "Never – B",
                "# Beta",
                "Early – B",
                "Late – B",
                "# ",
                "quiet.scn"
            ]
        );
        let search = |words: &str| Filter {
            words: words.to_owned(),
            kind: None,
        };
        assert_eq!(shown(&search("beta LATE")), ["# Beta", "Late – B"]);
        assert!(shown(&search("nowhere")).is_empty());
        let freight = Filter {
            kind: Some(DutyKind::Freight),
            ..Filter::default()
        };
        assert!(shown(&freight).is_empty());
        assert_eq!(board.others("Game.scn").len(), 1);
        // the next one after nine in the evening is that of tomorrow morning
        let next: Vec<_> = board
            .next((21, 0), 5)
            .into_iter()
            .map(|place| &*board.entries[place].title)
            .collect();
        assert_eq!(next, ["Early – B", "Late – B"]);
        assert_eq!(board.find(&board.entries[1].duty.train), Some(1));
    }

    #[test]
    fn numbers_get_their_space() {
        assert_eq!(spaced("TMS552111"), "TMS 552111");
        assert_eq!(spaced("R-61108"), "R-61108");
        assert_eq!(spaced("44213"), "44213");
        assert_eq!(number_in("na EP07-1010 i ET22-593 oraz SM42"), None);
    }

    proptest! {
        #[test]
        fn any_text_gives_a_title(about in "[ \\-–.,()A-Za-zżŁ0-9]{0,200}") {
            let (title, _) = titled(&about);
            prop_assert!(!title.is_empty());
        }

        #[test]
        fn garbage_does_no_harm(about in "\\PC{0,200}") {
            let _ = titled(&about);
        }
    }
}
