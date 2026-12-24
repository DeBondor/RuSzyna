// SPDX-License-Identifier: MPL-2.0
//! Choosing a drive: a scenery, a train of it, the time and the weather.

use std::collections::BTreeMap;

use rsz_launcher_core::date::Date;
use rsz_launcher_core::launcher::{SceneryRow, TrainRow};
use rsz_launcher_core::library::{Document, LocalText};
use rsz_launcher_core::play::{ClassicStart, ClockTime, Session, Start, Weather};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::text::Language;
use rsz_launcher_core::train::{Car, TrainPlace};

/// The documents to show: those which are there, and of a file under several names the one in the player's language. What there
/// is only in another language is better than nothing.
pub fn documents(all: &[Document], language: Language) -> Vec<&Document> {
    let mut shown: Vec<&Document> = Vec::new();
    for document in all.iter().filter(|document| document.there) {
        let known = shown
            .iter_mut()
            .find(|known| known.path.eq_ignore_ascii_case(&document.path));
        match known {
            Some(known) if document.language.eq_ignore_ascii_case(language.code()) => *known = document,
            Some(_) => {}
            None => shown.push(document),
        }
    }
    shown
}

/// The train of a scenery which was chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChosenTrain {
    /// Where it is written.
    pub place: Option<TrainPlace>,
    /// What it is.
    pub title: String,
}

/// What is to be driven. Several screens add to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    /// The file of the scenery, and its title.
    pub scenery: Option<(String, LocalText)>,
    /// Its train; without one, the player looks for one in the game.
    pub train: Option<ChosenTrain>,
    /// A train of one's own in the place of it, with its name.
    pub cars: Option<(String, Vec<Car>)>,
    /// Beside the track, and not in a cab.
    pub on_foot: bool,
    /// The time of the day, if it isn't that of the scenery.
    pub time: Option<ClockTime>,
    /// The day, if it isn't that of the scenery.
    pub date: Option<Date>,
    /// The weather, if it isn't that of the scenery.
    pub weather: Option<Weather>,
    /// Degrees Celsius, if they don't follow from the rest.
    pub temperature: Option<f64>,
    /// With fewer things which may go wrong.
    pub safe_mode: SafeMode,
}

impl Choice {
    /// Takes another scenery. The train belonged to the old one; the time, the weather and the train of one's own stay.
    pub fn take_scenery(&mut self, file: &str, title: &LocalText) {
        if self.scenery.as_ref().is_none_or(|(known, _)| known != file) {
            self.scenery = Some((file.to_owned(), title.clone()));
            self.train = None;
        }
    }

    /// The start of the game, once there is a scenery.
    pub fn start(&self, session: Session) -> Option<Start> {
        let (file, _) = self.scenery.as_ref()?;
        Some(Start {
            scenery: file.clone(),
            saved: None,
            train: self.train.as_ref().and_then(|train| train.place.clone()),
            // a train of one's own needs the place of one in the scenery
            cars: self
                .cars
                .as_ref()
                .filter(|_| self.has_train_place())
                .map(|(_, cars)| cars.clone()),
            vehicle: None,
            on_foot: self.on_foot,
            time: self.time,
            date: self.date,
            weather: self.weather,
            temperature: self.temperature,
            seed: None,
            session,
            safe_mode: self.safe_mode,
        })
    }

    /// The start of the original. It knows no weather and no time from outside.
    pub fn classic_start(&self) -> Option<ClassicStart> {
        let start = self.start(Session::Alone)?;
        Some(ClassicStart {
            scenery: start.scenery,
            train: start.train,
            cars: start.cars,
            on_foot: start.on_foot,
            safe_mode: start.safe_mode,
            ..ClassicStart::default()
        })
    }

    /// Whether a train of the scenery was chosen.
    pub fn has_train_place(&self) -> bool {
        self.train.as_ref().is_some_and(|train| train.place.is_some())
    }

    /// The names for the player: of the scenery, and of the train.
    pub fn titles(&self, language: Language) -> (String, String) {
        let scenery = self
            .scenery
            .as_ref()
            .map(|(file, title)| scenery_title(file, title, language));
        let own = self.cars.as_ref().filter(|_| self.has_train_place());
        let train = own.map(|(name, _)| name.clone());
        let train = train.or_else(|| self.train.as_ref().map(|train| train.title.clone()));
        (scenery.unwrap_or_default(), train.unwrap_or_default())
    }
}

/// The title of a scenery, or its file without the ending.
pub fn scenery_title(file: &str, title: &LocalText, language: Language) -> String {
    let text = title.text(language).trim();
    if text.is_empty() {
        file.rsplit_once('.').map_or(file, |(name, _)| name).to_owned()
    } else {
        text.to_owned()
    }
}

/// What tells a scenery from the others of the list, below its title: its group, or its file when the title says that already or
/// belongs to several.
pub fn scenery_group(row: &SceneryRow, all: &[SceneryRow], language: Language) -> String {
    let title = scenery_title(&row.file, &row.title, language);
    let group = row.category.text(language).trim();
    let same = |other: &&SceneryRow| other.title.text(language).trim() == title;
    let stem = row.file.rsplit_once('.').map_or(&*row.file, |(name, _)| name);
    if group.is_empty() || group == title || all.iter().filter(same).count() > 1 {
        // a title which is the file needs no second one
        if stem == title {
            String::new()
        } else {
            stem.to_owned()
        }
    } else {
        group.to_owned()
    }
}

/// What a train is: what its author wrote, or the vehicle at its head.
pub fn train_title(train: &TrainRow, language: Language) -> String {
    let written = train
        .train
        .description
        .text(language)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty());
    if let Some(written) = written {
        return written.to_owned();
    }
    let led = train
        .train
        .cars
        .iter()
        .find(|car| car.crew.drives())
        .or(train.train.cars.first());
    match led {
        Some(car) => car.model.to_uppercase(),
        None => train.train.track.clone(),
    }
}

/// The trains a player can take, first those which are described; the others are run by the computer.
pub fn trains_to_drive(trains: &[TrainRow]) -> Vec<&TrainRow> {
    let mut drivable: Vec<_> = trains.iter().filter(|train| train.train.drivable).collect();
    drivable.sort_by_key(|train| train.train.description.is_empty());
    drivable
}

/// The groups of the sceneries with the number of each, for the filter; the largest first.
pub fn categories(rows: &[SceneryRow], language: Language) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        *counts.entry(row.category.text(language).trim()).or_default() += 1;
    }
    let mut groups: Vec<_> = counts
        .into_iter()
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, count)| (name.to_owned(), count))
        .collect();
    groups.sort_by(|one, other| other.1.cmp(&one.1).then_with(|| one.0.cmp(&other.0)));
    groups
}

/// The places in `rows` of the sceneries of a group.
pub fn in_category(rows: &[SceneryRow], category: Option<&str>, language: Language) -> Vec<usize> {
    let belongs =
        |row: &SceneryRow| category.is_none_or(|wanted| row.category.text(language).trim() == wanted);
    let rows = rows.iter().enumerate();
    rows.filter(|(_, row)| belongs(row))
        .map(|(place, _)| place)
        .collect()
}

/// Reads a time as people type it: `14:05`, `14.05`, `1405`, `7`.
pub fn read_time(text: &str) -> Option<ClockTime> {
    let text = text.trim();
    let (hour, minute) = match text.split_once([':', '.', ',', ' ']) {
        Some(parts) => parts,
        None if text.len() > 2 && text.is_ascii() => text.split_at(text.len() - 2),
        None => (text, "0"),
    };
    let number = |text: &str, most: u8| {
        let digits = !text.is_empty() && text.len() <= 2 && text.bytes().all(|byte| byte.is_ascii_digit());
        digits
            .then(|| text.parse().ok())
            .flatten()
            .filter(|number| *number <= most)
    };
    Some(ClockTime {
        hour: number(hour, 23)?,
        minute: number(minute, 59)?,
    })
}

/// Reads a day: `2026-12-20` or `20.12.2026`.
pub fn read_date(text: &str) -> Option<Date> {
    let text = text.trim();
    if let Some(date) = Date::parse(text) {
        return Some(date);
    }
    let mut parts = text.split(['.', '/']);
    let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || year.len() != 4 {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
}

/// Reads degrees Celsius which can be on a Polish day.
pub fn read_temperature(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches('C').trim_end_matches('°').trim();
    let number: f64 = text.replace(',', ".").replace('−', "-").parse().ok()?;
    (-45.0..=45.0).contains(&number).then_some(number)
}

/// The kinds of weather, as they are offered.
pub const WEATHERS: [Weather; 15] = [
    Weather::Typical,
    Weather::Fair,
    Weather::Overcast,
    Weather::Precipitation,
    Weather::Showers,
    Weather::Storm,
    Weather::Fog,
    Weather::Frost,
    Weather::Thaw,
    Weather::Blizzard,
    Weather::Gale,
    Weather::Heat,
    Weather::Climate,
    Weather::Random,
    Weather::Live,
];

#[cfg(test)]
mod tests {
    use rsz_launcher_core::library::Train;
    use rsz_launcher_core::train::Crew;

    use super::*;

    fn row(file: &str, category: &str) -> SceneryRow {
        SceneryRow {
            file: file.to_owned(),
            category: LocalText::plain(category),
            ..SceneryRow::default()
        }
    }

    fn train(description: &str, drivable: bool) -> TrainRow {
        TrainRow {
            train: Train {
                file: "a.scn".to_owned(),
                lines: (3, 9),
                description: LocalText::plain(description),
                drivable,
                cars: vec![
                    Car {
                        model: "wagon".to_owned(),
                        ..Car::default()
                    },
                    Car {
                        model: "tek-4".to_owned(),
                        crew: Crew::Front,
                        ..Car::default()
                    },
                ],
                ..Train::default()
            },
            ..TrainRow::default()
        }
    }

    #[test]
    fn a_document_is_shown_once() {
        let document = |language: &str, path: &str, there| Document {
            language: language.to_owned(),
            path: path.to_owned(),
            label: language.to_owned(),
            there,
        };
        let all = [
            document("pl", "docs/a.txt", true),
            document("en", "Docs/A.txt", true),
            document("pl", "docs/b.pdf", true),
            document("", "docs/gone.pdf", false),
        ];
        let labels = |language| {
            documents(&all, language)
                .iter()
                .map(|document| document.label.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(Language::Polish), ["pl", "pl"]);
        assert_eq!(labels(Language::English), ["en", "pl"]);
    }

    #[test]
    fn a_choice_becomes_a_start() {
        let mut choice = Choice::default();
        assert_eq!(choice.start(Session::Alone), None);
        choice.take_scenery("a.scn", &LocalText::plain("The line"));
        choice.cars = Some(("Mine".to_owned(), vec![Car::default()]));
        let start = choice.start(Session::Alone).unwrap();
        assert_eq!(
            (start.scenery.as_str(), start.cars),
            ("a.scn", None),
            "there is no place for the own train"
        );

        let place = TrainPlace {
            file: "a.scn".to_owned(),
            lines: (3, 9),
        };
        choice.train = Some(ChosenTrain {
            place: Some(place.clone()),
            title: "Goods".to_owned(),
        });
        let start = choice.start(Session::Alone).unwrap();
        assert_eq!(start.train, Some(place));
        assert_eq!(start.cars.map(|cars| cars.len()), Some(1));
        assert_eq!(
            choice.titles(Language::English),
            ("The line".to_owned(), "Mine".to_owned())
        );
        assert_eq!(choice.classic_start().unwrap().scenery, "a.scn");

        choice.take_scenery("a.scn", &LocalText::plain("The line"));
        assert!(choice.train.is_some(), "the same scenery keeps the train");
        choice.take_scenery("b.scn", &LocalText::default());
        assert!(choice.train.is_none());
        assert_eq!(choice.titles(Language::Polish).0, "b");
    }

    #[test]
    fn titles_of_trains() {
        assert_eq!(
            train_title(&train("\n  Goods 4412 \nmore", true), Language::English),
            "Goods 4412"
        );
        assert_eq!(train_title(&train("", true), Language::English), "TEK-4");
        let trains = [train("", true), train("x", false), train("Goods", true)];
        let titles: Vec<_> = trains_to_drive(&trains)
            .into_iter()
            .map(|train| train_title(train, Language::Polish))
            .collect();
        assert_eq!(titles, ["Goods", "TEK-4"]);
    }

    #[test]
    fn groups_of_sceneries() {
        let rows = [
            row("a", "Lines"),
            row("b", ""),
            row("c", "Yards"),
            row("d", "Lines "),
        ];
        let groups = categories(&rows, Language::Polish);
        assert_eq!(groups, [("Lines".to_owned(), 2), ("Yards".to_owned(), 1)]);
        assert_eq!(in_category(&rows, Some("Lines"), Language::Polish), [0, 3]);
        assert_eq!(in_category(&rows, None, Language::Polish).len(), 4);
    }

    #[test]
    fn times_as_they_are_typed() {
        let time = |hour, minute| Some(ClockTime { hour, minute });
        for (text, expected) in [
            ("14:05", time(14, 5)),
            ("14.5", time(14, 5)),
            (" 7 ", time(7, 0)),
            ("705", time(7, 5)),
            ("2359", time(23, 59)),
            ("24:00", None),
            ("12:60", None),
            ("-1:00", None),
            ("1:2:3", None),
            ("", None),
            ("żź", None),
            ("ab:cd", None),
        ] {
            assert_eq!(read_time(text), expected, "{text:?}");
        }
    }

    #[test]
    fn days_and_degrees_as_they_are_typed() {
        assert_eq!(read_date("20.12.2026"), Date::new(2026, 12, 20));
        assert_eq!(read_date("2026-12-20"), Date::new(2026, 12, 20));
        for bad in ["", "31.2.2026", "1.1.26", "a.b.cccc", "1.1.2026.1"] {
            assert_eq!(read_date(bad), None, "{bad}");
        }
        assert_eq!(read_temperature("-5,5"), Some(-5.5));
        assert_eq!(read_temperature("−3 °C"), Some(-3.0));
        for bad in ["", "NaN", "99", "warm"] {
            assert_eq!(read_temperature(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_weather_is_offered() {
        use clap::ValueEnum as _;
        assert_eq!(WEATHERS.len(), Weather::value_variants().len());
        for weather in Weather::value_variants() {
            assert!(WEATHERS.contains(weather));
        }
    }

    proptest::proptest! {
        #[test]
        fn anything_can_be_typed(text in ".{0,12}") {
            read_time(&text);
            read_date(&text);
            read_temperature(&text);
        }
    }

    #[test]
    fn sceneries_of_one_title_are_told_apart() {
        let row = |file: &str, title: &str, group: &str| SceneryRow {
            file: file.to_owned(),
            title: LocalText::plain(title),
            category: LocalText::plain(group),
            ..SceneryRow::default()
        };
        let all = [
            row("sea_1.scn", "The sea", "Coast"),
            row("sea_2.scn", "The sea", "Coast"),
            row("hills.scn", "The hills", "South"),
            row("south.scn", "South", "South"),
            row("bare.scn", "", ""),
        ];
        let below: Vec<_> = all
            .iter()
            .map(|row| scenery_group(row, &all, Language::English))
            .collect();
        assert_eq!(below, ["sea_1", "sea_2", "South", "south", ""]);
    }
}
