// SPDX-License-Identifier: MPL-2.0
//! The first start: a few questions, one after another.

use rsz_launcher_core::find::Found;
use rsz_launcher_core::launcher::SceneryRow;
use rsz_launcher_core::library::LocalText;
use rsz_launcher_core::settings::{Experience, LanguageChoice};
use rsz_launcher_core::text::{Language, Level, plain};

/// Words in the names of sceneries which teach.
const TEACHING: [&str; 7] = [
    "tutorial",
    "samouczek",
    "szkoleni",
    "szkolen",
    "nauka",
    "poczatkuj",
    "beginner",
];

/// The scenery for the first drive: one which teaches, or one with a single train to take, which leaves nothing to
/// choose.
pub fn first_drive(rows: &[SceneryRow]) -> Option<&SceneryRow> {
    let drivable = || rows.iter().filter(|row| row.drivable > 0);
    let teaches = |row: &&SceneryRow| {
        let mut words = plain(&row.file);
        for text in [&row.title, &row.category]
            .into_iter()
            .flat_map(|text: &LocalText| text.0.values())
        {
            words.push(' ');
            words.push_str(&plain(text));
        }
        TEACHING.iter().any(|word| words.contains(word))
    };
    drivable()
        .filter(teaches)
        .min_by_key(|row| row.old)
        .or_else(|| drivable().min_by_key(|row| (row.old, row.drivable != 1, row.trains)))
}

/// A stop on the way to the first drive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stop {
    /// Which language to speak.
    #[default]
    Language,
    /// Where the original game is.
    Game,
    /// How well the player knows trains.
    Experience,
    /// What the computer can draw.
    Graphics,
    /// Off we go.
    Departure,
}

impl Stop {
    /// All of them.
    pub const ALL: [Self; 5] = [
        Self::Language,
        Self::Game,
        Self::Experience,
        Self::Graphics,
        Self::Departure,
    ];

    /// The key of its name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Language => "first.language",
            Self::Game => "first.game",
            Self::Experience => "first.experience",
            Self::Graphics => "first.graphics",
            Self::Departure => "first.departure",
        }
    }

    /// The next one.
    pub fn next(self) -> Option<Self> {
        let place = Self::ALL.iter().position(|stop| *stop == self)?;
        Self::ALL.get(place + 1).copied()
    }

    /// The one before.
    pub fn back(self) -> Option<Self> {
        let place = Self::ALL.iter().position(|stop| *stop == self)?;
        Self::ALL.get(place.checked_sub(1)?).copied()
    }
}

/// The answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    /// Where the player is.
    pub stop: Stop,
    /// The language; until it is chosen, that of the system.
    pub language: LanguageChoice,
    /// How well the player knows trains.
    pub experience: Option<Experience>,
}

impl Answers {
    /// Whether the player can go on. A game isn't needed to go on, as the launcher can also be looked at without one.
    pub fn can_go_on(&self) -> bool {
        self.stop != Stop::Experience || self.experience.is_some()
    }
}

/// The choice of a language as the settings keep it.
pub fn choice(language: Language) -> LanguageChoice {
    match language {
        Language::Polish => LanguageChoice::Pl,
        Language::English => LanguageChoice::En,
    }
}

/// How an installation which was found is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// Whole.
    Good,
    /// It works, but something is missing.
    Lacking,
    /// It can't be used.
    Broken,
}

/// Looks at an installation which was found.
pub fn health(found: &Found) -> Health {
    match found.check.findings.iter().map(|finding| finding.level).max() {
        _ if !found.check.is_usable() => Health::Broken,
        Some(Level::Warning | Level::Fault) => Health::Lacking,
        _ => Health::Good,
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::find::{Check, Source};
    use rsz_launcher_core::text::{Message, Notice};

    use super::*;

    #[test]
    fn the_first_drive_is_an_easy_one() {
        let row = |file: &str, drivable| SceneryRow {
            file: file.to_owned(),
            drivable,
            ..SceneryRow::default()
        };
        assert_eq!(first_drive(&[]), None);
        assert_eq!(first_drive(&[row("a", 0)]), None);
        let mut rows = vec![row("many", 9), row("one", 1), row("none", 0)];
        assert_eq!(first_drive(&rows).unwrap().file, "one");
        let mut lesson = row("x", 4);
        lesson.title = LocalText::plain("Szkolenie dla początkujących");
        rows.push(lesson);
        assert_eq!(first_drive(&rows).unwrap().file, "x");
    }

    #[test]
    fn the_way_has_no_gaps() {
        let mut stop = Stop::default();
        let mut way = vec![stop];
        while let Some(next) = stop.next() {
            assert_eq!(next.back(), Some(stop));
            stop = next;
            way.push(stop);
        }
        assert_eq!(way, Stop::ALL);
        assert_eq!(Stop::Language.back(), None);
    }

    #[test]
    fn experience_has_to_be_told() {
        let mut answers = Answers {
            stop: Stop::Experience,
            ..Answers::default()
        };
        assert!(!answers.can_go_on());
        answers.experience = Some(Experience::KnowMyWay);
        assert!(answers.can_go_on());
        assert_eq!(choice(Language::English), LanguageChoice::En);
    }

    #[test]
    fn installations_are_judged() {
        let found = |levels: &[Level]| Found {
            root: "x".into(),
            source: Source::Steam,
            check: Check {
                sceneries: 5,
                findings: levels
                    .iter()
                    .map(|level| Notice {
                        level: *level,
                        message: Message::plain("x"),
                    })
                    .collect(),
                ..Check::default()
            },
        };
        assert_eq!(health(&found(&[])), Health::Good);
        assert_eq!(health(&found(&[Level::Note, Level::Warning])), Health::Lacking);
        assert_eq!(health(&found(&[Level::Fault])), Health::Broken);
    }
}
