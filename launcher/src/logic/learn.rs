// SPDX-License-Identifier: MPL-2.0
//! The lessons: short pages to read before one drives. A lesson doesn't promise what the game can't show yet.

use std::collections::BTreeSet;

use rsz_launcher_core::launcher::DutyKind;
use rsz_launcher_core::settings::keys::{KeyRow, Keys};
use rsz_launcher_core::text::Language;

use crate::logic::board::Board;

/// The lights of a signal, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    /// A lamp which is dark.
    Dark,
    /// Red.
    Red,
    /// Green.
    Green,
    /// Green, blinking.
    GreenBlinking,
    /// Orange.
    Orange,
    /// Orange, blinking.
    OrangeBlinking,
    /// White.
    White,
    /// White, blinking.
    WhiteBlinking,
    /// Blue.
    Blue,
}

/// A piece of a lesson.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A few sentences.
    Text(&'static str),
    /// A number of steps, one after another.
    Steps(&'static [&'static str]),
    /// What not to forget.
    Remember(&'static str),
    /// Signals: the lights, the name, and what they mean.
    Signals(&'static [(&'static [Light], &'static str, &'static str)]),
    /// The player's own keys for these actions.
    Keys(&'static [&'static str]),
}

/// With what a lesson is tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trial {
    /// A locomotive under the wire, which can be woken from the battery up.
    Electric,
    /// A train with people, and with a timetable.
    Passenger,
    /// A train with goods.
    Freight,
    /// Shunting, or a locomotive alone.
    Light,
    /// A session with somebody else.
    Together,
}

/// A lesson.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lesson {
    /// Its name in the memory of the window.
    pub id: &'static str,
    /// The key of its title.
    pub title: &'static str,
    /// The key of what it is about.
    pub about: &'static str,
    /// How long one reads.
    pub minutes: u32,
    /// What is in it.
    pub parts: &'static [Part],
    /// With what it is tried.
    pub trial: Trial,
    /// The series on its picture.
    pub series: &'static str,
}

use Light::{Blue, Dark, Green, GreenBlinking, Orange, OrangeBlinking, Red, White, WhiteBlinking};

/// All lessons in the order they are meant to be read in.
pub const LESSONS: &[Lesson] = &[
    Lesson {
        id: "first",
        title: "lesson.first",
        about: "lesson.first.about",
        minutes: 4,
        parts: &[
            Part::Text("lesson.first.start"),
            Part::Steps(&[
                "lesson.first.battery",
                "lesson.first.pantograph",
                "lesson.first.breaker",
                "lesson.first.converter",
                "lesson.first.brakes",
                "lesson.first.reverser",
                "lesson.first.power",
            ]),
            Part::Keys(&[
                "batterytoggle",
                "pantographtogglefront",
                "linebreakertoggle",
                "convertertoggle",
                "compressortoggle",
                "reverserincrease",
                "mastercontrollerincrease",
                "mastercontrollerdecrease",
            ]),
            Part::Remember("lesson.first.remember"),
        ],
        trial: Trial::Electric,
        series: "EP07",
    },
    Lesson {
        id: "signals",
        title: "lesson.signals",
        about: "lesson.signals.about",
        minutes: 5,
        parts: &[
            Part::Text("lesson.signals.start"),
            Part::Signals(&[
                (&[Dark, Dark, Red, Dark, Dark], "signal.s1", "signal.s1.text"),
                (&[Green, Dark, Dark, Dark, Dark], "signal.s2", "signal.s2.text"),
                (
                    &[GreenBlinking, Dark, Dark, Dark, Dark],
                    "signal.s3",
                    "signal.s3.text",
                ),
                (
                    &[Dark, OrangeBlinking, Dark, Dark, Dark],
                    "signal.s4",
                    "signal.s4.text",
                ),
                (&[Dark, Orange, Dark, Dark, Dark], "signal.s5", "signal.s5.text"),
                (
                    &[Green, Dark, Dark, Orange, Dark],
                    "signal.s10",
                    "signal.s10.text",
                ),
                (
                    &[Dark, Orange, Dark, Orange, Dark],
                    "signal.s13",
                    "signal.s13.text",
                ),
            ]),
            Part::Text("lesson.signals.speed"),
            Part::Remember("lesson.signals.remember"),
        ],
        trial: Trial::Passenger,
        series: "EP09",
    },
    Lesson {
        id: "brakes",
        title: "lesson.brakes",
        about: "lesson.brakes.about",
        minutes: 5,
        parts: &[
            Part::Text("lesson.brakes.start"),
            Part::Text("lesson.brakes.pipe"),
            Part::Steps(&[
                "lesson.brakes.early",
                "lesson.brakes.hold",
                "lesson.brakes.release",
                "lesson.brakes.stop",
            ]),
            Part::Keys(&[
                "trainbrakeincrease",
                "trainbrakedecrease",
                "trainbrakerelease",
                "independentbrakeincrease",
                "independentbrakedecrease",
                "trainbrakeemergency",
            ]),
            Part::Remember("lesson.brakes.remember"),
        ],
        trial: Trial::Freight,
        series: "ET41",
    },
    Lesson {
        id: "vigilance",
        title: "lesson.vigilance",
        about: "lesson.vigilance.about",
        minutes: 2,
        parts: &[
            Part::Text("lesson.vigilance.start"),
            Part::Text("lesson.vigilance.magnet"),
            Part::Keys(&["alerteracknowledge"]),
            Part::Remember("lesson.vigilance.remember"),
        ],
        trial: Trial::Passenger,
        series: "EP05",
    },
    Lesson {
        id: "timetable",
        title: "lesson.timetable",
        about: "lesson.timetable.about",
        minutes: 3,
        parts: &[
            Part::Text("lesson.timetable.start"),
            Part::Steps(&[
                "lesson.timetable.km",
                "lesson.timetable.speed",
                "lesson.timetable.times",
                "lesson.timetable.early",
            ]),
            Part::Remember("lesson.timetable.remember"),
        ],
        trial: Trial::Passenger,
        series: "EN76",
    },
    Lesson {
        id: "passengers",
        title: "lesson.passengers",
        about: "lesson.passengers.about",
        minutes: 3,
        parts: &[
            Part::Text("lesson.passengers.start"),
            Part::Steps(&[
                "lesson.passengers.stop",
                "lesson.passengers.open",
                "lesson.passengers.close",
                "lesson.passengers.go",
            ]),
            Part::Keys(&[
                "doorpermitleft",
                "doorpermitright",
                "doorcloseall",
                "departureannounce",
            ]),
            Part::Remember("lesson.passengers.remember"),
        ],
        trial: Trial::Passenger,
        series: "EN57",
    },
    Lesson {
        id: "shunting",
        title: "lesson.shunting",
        about: "lesson.shunting.about",
        minutes: 4,
        parts: &[
            Part::Text("lesson.shunting.start"),
            Part::Signals(&[
                (&[Blue], "signal.ms1", "signal.ms1.text"),
                (&[White], "signal.ms2", "signal.ms2.text"),
                (
                    &[Dark, Dark, Dark, Dark, WhiteBlinking],
                    "signal.sz",
                    "signal.sz.text",
                ),
            ]),
            Part::Steps(&[
                "lesson.shunting.approach",
                "lesson.shunting.couple",
                "lesson.shunting.pipe",
                "lesson.shunting.test",
            ]),
            Part::Keys(&[
                "nearestcarcouplingincrease",
                "nearestcarcouplingdisconnect",
                "sit",
            ]),
            Part::Remember("lesson.shunting.remember"),
        ],
        trial: Trial::Light,
        series: "SM42",
    },
    Lesson {
        id: "together",
        title: "lesson.together",
        about: "lesson.together.about",
        minutes: 2,
        parts: &[
            Part::Text("lesson.together.start"),
            Part::Text("lesson.together.radio"),
            Part::Keys(&[
                "push_to_talk",
                "chat",
                "map",
                "radiochannelincrease",
                "radiochanneldecrease",
            ]),
            Part::Remember("lesson.together.remember"),
        ],
        trial: Trial::Together,
        series: "Vectron",
    },
];

/// The first lesson which wasn't read.
pub fn next(read: &BTreeSet<String>) -> Option<&'static Lesson> {
    LESSONS.iter().find(|lesson| !read.contains(lesson.id))
}

/// The place of a lesson in their order.
pub fn place(lesson: &Lesson) -> usize {
    LESSONS
        .iter()
        .position(|known| known.id == lesson.id)
        .unwrap_or_default()
}

/// The lesson behind another one.
pub fn after(lesson: &Lesson) -> Option<&'static Lesson> {
    LESSONS.get(place(lesson) + 1)
}

/// The duty a lesson is tried with: a short one of its kind, and not the same for each lesson.
pub fn duty(lesson: &Lesson, board: &Board) -> Option<usize> {
    /// Among so many of the shortest each lesson has its own.
    const SHORTEST: usize = 5;

    let fits = |entry: &crate::logic::board::Entry| {
        let duty = &entry.duty;
        match lesson.trial {
            Trial::Electric => duty.wires && !entry.is_unit() && duty.kind != DutyKind::Light,
            Trial::Passenger => duty.kind == DutyKind::Passenger && duty.timetable.is_some(),
            Trial::Freight => duty.kind == DutyKind::Freight,
            Trial::Light => duty.kind == DutyKind::Light,
            Trial::Together => false,
        }
    };
    let mut fitting: Vec<_> = board
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.duty.automatic && fits(entry))
        .collect();
    // a way nobody knows comes behind all which are known
    let way = |distance: Option<f32>| distance.filter(|way| *way >= 1.0).unwrap_or(f32::MAX);
    fitting.sort_by(|(_, one), (_, other)| way(one.duty.distance).total_cmp(&way(other.duty.distance)));
    fitting.truncate(SHORTEST);
    let own = place(lesson) % fitting.len().max(1);
    fitting.get(own).map(|(place, _)| *place)
}

/// The keys of a combination, each by itself: `Shift + B` is two of them.
pub fn caps(chord: &str) -> Vec<&str> {
    chord.split(" + ").filter(|key| !key.is_empty()).collect()
}

/// The actions of a lesson with the keys the player has for them. One without a key is there too, with none.
pub fn keys(wanted: &[&str], keys: &Keys, language: Language) -> Vec<(String, Vec<String>)> {
    let find = |action: &&str| keys.rows.iter().find(|row| row.action == *action);
    let labels = |row: &KeyRow| {
        row.keys
            .iter()
            .map(|key| key.label.text(language).to_owned())
            .collect()
    };
    wanted
        .iter()
        .filter_map(find)
        .map(|row| (row.name.text(language).to_owned(), labels(row)))
        .collect()
}

#[cfg(test)]
mod tests {
    use rsz_input::Action;

    use super::*;

    #[test]
    fn lessons_are_whole() {
        let mut ids = BTreeSet::new();
        for lesson in LESSONS {
            assert!(ids.insert(lesson.id), "{} is there twice", lesson.id);
            assert!((1..=10).contains(&lesson.minutes));
            assert!(
                matches!(lesson.parts.first(), Some(Part::Text(_))),
                "{} begins with no word",
                lesson.id
            );
            assert!(
                matches!(lesson.parts.last(), Some(Part::Remember(_))),
                "{} ends with no word",
                lesson.id
            );
            for part in lesson.parts {
                if let Part::Keys(actions) = part {
                    for action in *actions {
                        assert!(
                            Action::all().any(|known| known.name() == *action && known.takes_keys()),
                            "{}: there is no action {action}",
                            lesson.id
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn one_lesson_follows_another() {
        let mut read = BTreeSet::new();
        assert_eq!(next(&read).map(|lesson| lesson.id), Some("first"));
        read.insert("first".to_owned());
        read.insert("a lesson of an older version".to_owned());
        assert_eq!(next(&read).map(|lesson| lesson.id), Some("signals"));
        read.extend(LESSONS.iter().map(|lesson| lesson.id.to_owned()));
        assert_eq!(next(&read), None);
        assert_eq!(after(&LESSONS[0]).map(|lesson| lesson.id), Some("signals"));
        assert_eq!(LESSONS.last().and_then(after), None);
    }

    #[test]
    fn a_lesson_is_tried_with_a_short_drive_of_its_kind() {
        use rsz_launcher_core::launcher::Duty;

        let duty = |kind, distance, automatic| Duty {
            kind,
            distance,
            automatic,
            timetable: Some("a".to_owned()),
            ..Duty::default()
        };
        let duties = vec![
            duty(DutyKind::Freight, Some(3.0), true),
            duty(DutyKind::Freight, None, false),
            duty(DutyKind::Freight, Some(40.0), false),
            duty(DutyKind::Light, None, false),
        ];
        let board = Board::new(duties, Vec::new(), Language::Polish);
        let tried = |trial| {
            let lesson = Lesson { trial, ..LESSONS[0] };
            super::duty(&lesson, &board).map(|place| board.entries[place].duty.clone())
        };
        assert_eq!(tried(Trial::Freight).and_then(|duty| duty.distance), Some(40.0));
        assert_eq!(tried(Trial::Light).map(|duty| duty.kind), Some(DutyKind::Light));
        assert_eq!(tried(Trial::Passenger), None);
        assert_eq!(tried(Trial::Together), None);
    }

    #[test]
    fn a_combination_is_pressed_key_by_key() {
        assert_eq!(caps("Ctrl + Shift + B"), ["Ctrl", "Shift", "B"]);
        assert_eq!(caps("Num +"), ["Num +"]);
        assert_eq!(caps("Shift + Num +"), ["Shift", "Num +"]);
        assert!(caps("").is_empty());
    }
}
