// SPDX-License-Identifier: MPL-2.0
//! The first start: a few questions, one after another, how one goes from one to the next, and which drive is the first.

use rsz_launcher_core::find::Found;
use rsz_launcher_core::launcher::DutyKind;
use rsz_launcher_core::settings::{Experience, LanguageChoice, Quality};
use rsz_launcher_core::text::{Language, Level, plain};

use crate::logic::board::{Board, Entry};

/// Words of duties which ask for more than driving from station to station: shunting, changing cabs, and keys of the original.
const HARD: [&str; 14] = [
    "manewr",
    "rozrzad",
    "odczep",
    "podczep",
    "przylacz",
    "odlacz",
    "popych",
    "oblot",
    "zmien kabin",
    "zmieniamy kabin",
    "zmiana kabin",
    "shift",
    "ctrl",
    "shunt",
];
/// Words of duties which teach.
const TEACHING: [&str; 5] = ["samoucz", "szkolen", "poczatkuj", "tutorial", "beginner"];
/// The scenery the original is tested with.
const TESTS: [&str; 1] = ["td.scn"];

/// How much a duty asks of somebody who drives for the first time; nothing when it isn't one for them at all.
fn burden(entry: &Entry, language: Language) -> Option<i32> {
    let duty = &entry.duty;
    let file = duty.scenery.rsplit(['/', '\\']).next().unwrap_or_default();
    if duty.automatic || duty.route.is_none() || TESTS.iter().any(|test| file.eq_ignore_ascii_case(test)) {
        return None;
    }
    duty.timetable.as_ref()?;
    let (hour, minute) = duty.departs?;
    let minutes = i32::from(hour) * 60 + i32::from(minute);
    // by day, with time until it gets dark also in winter
    let dark = (6 * 60 + 30 - minutes).max(minutes - 15 * 60).max(0);
    let tonnes = (duty.mass / 1000.0).clamp(0.0, 5000.0) as i32;
    let cars = duty.cars.len().min(100) as i32;
    let far = match duty.distance {
        Some(kilometres) if kilometres.is_finite() => ((kilometres - 12.0).abs().min(300.0) * 1.5) as i32,
        _ => 30,
    };
    let kind = match duty.kind {
        DutyKind::Passenger => 0,
        DutyKind::Light => 25,
        DutyKind::Freight => 40,
    };
    let about = duty.about.text(language);
    let words = plain(about);
    let has = |all: &[&str]| all.iter().any(|word| words.contains(word));
    let mut points = dark / 3 + (tonnes - 150).max(0) / 5 + (cars - 3).max(0) * 4 + far + kind;
    points -= if entry.is_unit() { 20 } else { 0 };
    points += if has(&HARD) { 60 } else { 0 };
    points -= if has(&TEACHING) { 40 } else { 0 };
    // a duty nobody described leaves a beginner alone, and letters of another alphabet look like a fault
    points += if words.trim().len() < 30 { 20 } else { 0 };
    points += if about.contains(['\u{fffd}', 'Ã', 'Å', '¹', '³', 'œ']) {
        60
    } else {
        0
    };
    Some(points)
}

/// The duty for the first drive: short, light, by day and with a timetable. Where nothing is like that it is the first there is.
pub fn first_duty(board: &Board, language: Language) -> Option<usize> {
    let entries = || board.entries.iter().enumerate();
    entries()
        .filter_map(|(place, entry)| Some((burden(entry, language)?, place)))
        .min()
        .map(|(_, place)| place)
        .or_else(|| {
            entries()
                .find(|(_, entry)| !entry.duty.automatic)
                .map(|(place, _)| place)
        })
}

/// A stop on the way to the first drive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stop {
    /// Which language to speak. It is asked only when the system speaks neither.
    Language,
    /// Where the original game is.
    #[default]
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
    const ALL: [Self; 5] = [
        Self::Language,
        Self::Game,
        Self::Experience,
        Self::Graphics,
        Self::Departure,
    ];

    /// Those on the way, with the question for the language or without it.
    pub fn way(language: bool) -> &'static [Self] {
        &Self::ALL[usize::from(!language)..]
    }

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
}

/// The answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    /// Where the player is.
    pub stop: Stop,
    /// The language has to be asked for.
    pub asks_language: bool,
    /// The language; until it is chosen, that of the system.
    pub language: LanguageChoice,
    /// How well the player knows trains.
    pub experience: Option<Experience>,
    /// The quality of the picture, if it isn't the one which was suggested.
    pub quality: Option<Quality>,
}

impl Answers {
    /// At the first stop, with the language the system speaks, as `pl_PL`, if it says.
    pub fn new(system: Option<&str>, spoken: Language) -> Self {
        let asks_language = system.and_then(Language::from_code).is_none();
        Self {
            stop: Stop::way(asks_language).first().copied().unwrap_or_default(),
            asks_language,
            language: choice(spoken),
            ..Self::default()
        }
    }

    /// The stops on the way.
    pub fn way(&self) -> &'static [Stop] {
        Stop::way(self.asks_language)
    }

    fn beside(&self, back: bool) -> Option<Stop> {
        let place = self.way().iter().position(|stop| *stop == self.stop)?;
        let place = if back { place.checked_sub(1)? } else { place + 1 };
        self.way().get(place).copied()
    }

    /// The next stop.
    pub fn next(&self) -> Option<Stop> {
        self.beside(false)
    }

    /// The one before.
    pub fn back(&self) -> Option<Stop> {
        self.beside(true)
    }

    /// Whether the player can go on. A game isn't needed to go on, as the launcher can also be looked at without one.
    pub fn can_go_on(&self) -> bool {
        self.stop != Stop::Experience || self.experience.is_some()
    }

    /// Whether the player can go straight to a stop: back always, and forward past nothing which waits for an answer.
    pub fn can_go_to(&self, stop: Stop) -> bool {
        stop <= self.stop || (stop <= Stop::Experience || self.experience.is_some())
    }
}

/// Seconds until the words of a stop have come in.
const COMES: f32 = 0.42;
/// Seconds until those of the one before are gone.
const GOES: f32 = 0.14;
/// So far from their place the coming words begin, and so far the others go, in lengths of [`u`](crate::theme::u).
const FROM: (f32, f32) = (72.0, 44.0);

/// Where words are beside their place, and how much of them is seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    /// To the right of it; to the left when it is less than nothing.
    pub aside: f32,
    /// 0 to 1.
    pub seen: f32,
}

/// The words of a stop so many seconds after one went there, forward or back. They come from the side one goes to.
pub fn coming(seconds: f32, forward: bool) -> Way {
    // the spring of `ui::motion`, from rest
    let far = 6.6 / COMES * seconds.max(0.0);
    let aside = FROM.0 * (1.0 + far) * (-far).exp();
    // the others are nearly gone before these are seen
    let part = ((seconds - GOES * 0.5) / 0.2).clamp(0.0, 1.0);
    Way {
        aside: if forward { aside } else { -aside },
        seen: 1.0 - (1.0 - part).powi(2),
    }
}

/// The words of the stop before, from where they were when one left. Nothing once they are gone.
pub fn going(seconds: f32, forward: bool, from: Way) -> Option<Way> {
    let part = seconds.max(0.0) / GOES;
    let away = FROM.1 * part * part;
    (part < 1.0).then(|| Way {
        aside: from.aside + if forward { -away } else { away },
        seen: from.seen * (1.0 - part),
    })
}

/// Whether nothing moves any more.
pub fn has_come(seconds: f32) -> bool {
    seconds >= COMES * 1.3
}

/// The first sentences of a description, as many as fit in `most` letters. A single one which is longer is cut between two words.
pub fn opening(words: &str, most: usize) -> String {
    let words = words.trim();
    let Some((far, _)) = words.char_indices().nth(most) else {
        return words.to_owned();
    };
    let near = words.get(..far).unwrap_or_default();
    // a full stop after a short word is mostly that of an abbreviation, as in "st. Szumin"
    let ends = |place: usize| {
        let (before, after) = near.split_at(place);
        let before = before.trim_end_matches(|letter: char| !letter.is_alphanumeric());
        let word = before.rsplit(|letter: char| !letter.is_alphanumeric()).next();
        let long = word.is_some_and(|word| word.chars().count() > 3);
        let mut after = after.chars().skip(1);
        long && after.next().is_some_and(char::is_whitespace) && after.next().is_some_and(char::is_uppercase)
    };
    let stops = near.match_indices(['.', '!', '?']);
    if let Some((place, mark)) = stops.rev().find(|(place, _)| ends(*place)) {
        return near.get(..place + mark.len()).unwrap_or_default().to_owned();
    }
    let whole = near.rfind(char::is_whitespace).unwrap_or(far);
    let cut = near.get(..whole).unwrap_or(near);
    format!(
        "{}…",
        cut.trim_end_matches(|letter: char| !letter.is_alphanumeric())
    )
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
    use rsz_launcher_core::launcher::Duty;
    use rsz_launcher_core::library::LocalText;
    use rsz_launcher_core::text::{Message, Notice};

    use super::*;

    fn duty(scenery: &str, change: impl FnOnce(&mut Duty)) -> Duty {
        let mut duty = Duty {
            scenery: scenery.to_owned(),
            route: Some(("Szumin".to_owned(), scenery.to_owned())),
            departs: Some((9, 0)),
            distance: Some(14.0),
            timetable: Some("szumin".to_owned()),
            about: LocalText::plain("Pociąg zatrzymuje się na wszystkich stacjach i przystankach."),
            kind: DutyKind::Passenger,
            mass: 130_000.0,
            ..Duty::default()
        };
        change(&mut duty);
        duty
    }

    fn first(duties: Vec<Duty>) -> Option<String> {
        let board = Board::new(duties, Vec::new(), Language::Polish);
        first_duty(&board, Language::Polish).map(|place| board.entries[place].duty.scenery.clone())
    }

    #[test]
    fn the_first_drive_is_short_and_light_and_by_day() {
        let hard = vec![
            duty("night.scn", |duty| duty.departs = Some((22, 0))),
            duty("heavy.scn", |duty| duty.mass = 1_800_000.0),
            duty("far.scn", |duty| duty.distance = Some(80.0)),
            duty("goods.scn", |duty| duty.kind = DutyKind::Freight),
            duty("shunts.scn", |duty| {
                duty.about =
                    LocalText::plain("Po przyjeździe wykonaj manewry i odczep wagony od lokomotywy.");
            }),
            duty("keys.scn", |duty| {
                duty.about =
                    LocalText::plain("Zahamuj, a potem naciśnij SHIFT+H i czekaj na sygnał odjazdu.");
            }),
            duty("letters.scn", |duty| {
                duty.about = LocalText::plain("Poci¹g zatrzymuje siê na wszystkich stacjach i przystankach.");
            }),
            duty("silent.scn", |duty| duty.about = LocalText::default()),
        ];
        for one in &hard {
            let both = vec![one.clone(), duty("easy.scn", |_| ())];
            assert_eq!(first(both).as_deref(), Some("easy.scn"), "{}", one.scenery);
        }
        let mut all = hard;
        all.push(duty("easy.scn", |_| ()));
        assert_eq!(first(all).as_deref(), Some("easy.scn"));
    }

    #[test]
    fn a_description_begins_with_whole_sentences() {
        let told = "Ruszamy ze st. Szumin. Pociąg staje wszędzie. Potem jest dużo innych rzeczy";
        assert_eq!(opening(told, 60), "Ruszamy ze st. Szumin. Pociąg staje wszędzie.");
        assert_eq!(opening(told, 30), "Ruszamy ze st. Szumin.");
        assert_eq!(opening(told, 20), "Ruszamy ze st…");
        assert_eq!(opening(told, 500), told);
        assert_eq!(
            opening("Wracamy (Szumin). Potem dalej jeszcze", 25),
            "Wracamy (Szumin)."
        );
        assert_eq!(opening("Żółćżółćżółć", 5), "Żółćż…");
        assert_eq!(
            (opening("", 5), opening("abc", 0)),
            (String::new(), "…".to_owned())
        );
    }

    #[test]
    fn what_is_no_duty_for_a_player_is_never_the_first() {
        let never = |change: fn(&mut Duty)| {
            vec![
                duty("x.scn", change),
                duty("night.scn", |duty| duty.departs = Some((23, 0))),
            ]
        };
        assert_eq!(
            first(never(|duty| duty.automatic = true)).as_deref(),
            Some("night.scn")
        );
        assert_eq!(
            first(never(|duty| duty.timetable = None)).as_deref(),
            Some("night.scn")
        );
        let test = vec![
            duty("td.scn", |_| ()),
            duty("night.scn", |duty| duty.departs = Some((23, 0))),
        ];
        assert_eq!(first(test).as_deref(), Some("night.scn"));
        // better a drive without a timetable than none
        assert_eq!(
            first(vec![duty("only.scn", |duty| duty.timetable = None)]).as_deref(),
            Some("only.scn")
        );
        assert_eq!(first(vec![duty("game.scn", |duty| duty.automatic = true)]), None);
        assert_eq!(first(Vec::new()), None);
    }

    #[test]
    fn numbers_out_of_a_broken_file_do_no_harm() {
        let odd = duty("odd.scn", |duty| {
            duty.distance = Some(f32::NAN);
            duty.mass = f64::INFINITY;
        });
        assert_eq!(first(vec![odd]).as_deref(), Some("odd.scn"));
    }

    #[test]
    fn the_language_is_asked_only_when_the_system_speaks_neither() {
        let known = Answers::new(Some("pl-PL"), Language::Polish);
        assert_eq!((known.stop, known.way().len()), (Stop::Game, 4));
        assert_eq!(known.back(), None);
        for system in [None, Some("de-DE")] {
            let asked = Answers::new(system, Language::English);
            assert_eq!((asked.stop, asked.way().len()), (Stop::Language, 5));
        }
    }

    #[test]
    fn the_way_has_no_gaps() {
        for asks_language in [false, true] {
            let mut answers = Answers {
                asks_language,
                stop: Stop::way(asks_language)[0],
                ..Answers::default()
            };
            let mut way = vec![answers.stop];
            while let Some(next) = answers.next() {
                let before = answers.stop;
                answers.stop = next;
                assert_eq!(answers.back(), Some(before));
                way.push(next);
            }
            assert_eq!(way, Stop::way(asks_language));
        }
    }

    #[test]
    fn experience_has_to_be_told() {
        let mut answers = Answers {
            stop: Stop::Experience,
            ..Answers::default()
        };
        assert!(!answers.can_go_on() && !answers.can_go_to(Stop::Departure));
        assert!(answers.can_go_to(Stop::Game));
        answers.experience = Some(Experience::KnowMyWay);
        assert!(answers.can_go_on() && answers.can_go_to(Stop::Departure));
        assert_eq!(choice(Language::English), LanguageChoice::En);
    }

    #[test]
    fn words_come_from_where_one_goes() {
        let (ahead, back) = (coming(0.0, true), coming(0.0, false));
        assert!(ahead.aside > 40.0 && back.aside == -ahead.aside && ahead.seen == 0.0);
        let mut last = ahead;
        for step in 1..=60 {
            let now = coming(step as f32 * COMES / 60.0, true);
            assert!(now.aside < last.aside && now.aside >= 0.0 && now.seen >= last.seen);
            last = now;
        }
        assert!(last.aside < 1.0 && last.seen == 1.0);
        assert!(has_come(1.0) && !has_come(0.3));
    }

    #[test]
    fn words_go_from_where_they_were() {
        let half = Way {
            aside: 20.0,
            seen: 0.5,
        };
        assert_eq!(going(0.0, true, half), Some(half));
        let later = going(0.1, true, half).unwrap();
        assert!(later.aside < half.aside && later.seen < half.seen);
        assert!(going(0.1, false, half).unwrap().aside > half.aside);
        assert_eq!(going(GOES, true, half), None);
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
