// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/MemCell.cpp, world/EvLaunch.cpp, simulation/simulationstateserializer.cpp
//! The small nodes: memory cells, event launchers and sounds.

use rsz_core::glam::DVec3;
use rsz_text::{Breaks, Case, leading_f64, leading_i64};
use serde::{Deserialize, Serialize};

use crate::input::{Input, shown, some_name};
use crate::place::Place;
use crate::{Name, Node};

impl Node {
    /// Reads the four words which begin every node: the farthest and the nearest distance, the name and the type. The
    /// type stays as the word read last.
    pub(crate) fn read(input: &mut Input<'_>, case: Case) -> Self {
        let node = Self {
            range_max: input.value("the farthest distance to see a node from"),
            range_min: input.value("the nearest distance to see a node from"),
            name: some_name(input.name_in("the name of a node", case)),
        };
        if !input.next() {
            input.report_end("the type of a node");
        }
        node
    }
}

/// A place which holds a text and two numbers, which events change and compare and trains obey.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryCell {
    /// Its name.
    pub node: Node,
    /// Where it is, in the world.
    pub position: DVec3,
    /// The text, as written.
    pub text: Name,
    /// The two numbers.
    pub values: [f64; 2],
    /// The track it belongs to.
    pub track: Option<Name>,
}

impl MemoryCell {
    pub(crate) fn read(node: Node, place: &Place, input: &mut Input<'_>) -> Self {
        let cell = Self {
            node,
            position: place.point(input.point("the place of a memory cell")),
            text: input.cased_name("the text of a memory cell"),
            values: [(); 2].map(|()| input.number_or_star("a value of a memory cell")),
            track: some_name(input.name("the track of a memory cell")),
        };
        input.next();
        if !input.is("endmemcell") {
            let found = shown(&input.word);
            input.error(format!("expected \"endmemcell\", found \"{found}\""));
            // what follows may be a statement of its own
            input.put_back();
        }
        cell
    }
}

/// What the player or a driver sets a launcher off with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    /// A key by its code: that of the capital letter or of the character on it. Shift counts only for a key given by
    /// the number of a capital letter.
    Key {
        /// The code of the key.
        code: u8,
        /// With shift.
        shift: bool,
    },
    /// A radio message: `radio_call1` is -1, `radio_call3` is -3.
    Radio(i32),
}

impl Trigger {
    /// The keyboard has names for the capital letters, digits and the characters on keys. Others are unknown.
    fn from_code(code: i64) -> Option<Self> {
        let (code, shift) = match u8::try_from(code) {
            Ok(code @ b'A'..=b'Z') => (code, true),
            Ok(code @ b'a'..=b'z') => (code - 32, false),
            Ok(code) if code < b'z' => (code, false),
            _ => return (code < 0).then(|| Self::Radio(code.max(i32::MIN.into()) as i32)),
        };
        (code != 0).then_some(Self::Key { code, shift })
    }

    /// Reads the word read last.
    fn from_word(input: &Input<'_>) -> Option<Self> {
        let word = input.word.as_str();
        let code = match (word, word.as_bytes()) {
            ("none" | "", _) => return None,
            ("radio_call1", _) => -1,
            ("radio_call3", _) => -3,
            (_, [character]) => i64::from(*character),
            _ => leading_i64(word).map_or(0, |(code, _)| code),
        };
        let trigger = Self::from_code(code);
        if trigger.is_none() {
            input.error(format!("unknown key \"{}\" of an event launcher", shown(word)));
        }
        trigger
    }
}

/// When a launcher goes off by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Timing {
    /// Never.
    #[default]
    Never,
    /// As soon as it can, and never again.
    Once,
    /// Again and again, after so many seconds.
    Every(f64),
    /// At a time of the day.
    At {
        /// 0 to 23 as a rule; the author may have written anything.
        hour: i32,
        /// 0 to 59 as a rule.
        minute: i32,
    },
}

impl Timing {
    fn from_number(number: f64) -> Self {
        // "at 10000" in seconds stands for once
        if number == -10_000.0 {
            Self::Once
        } else if number < 0.0 {
            Self::Every(-number)
        } else if number > 0.0 {
            let minute = (number as i64 % 100) as i32;
            Self::At {
                hour: ((number - f64::from(minute)) as i64 / 100).min(i32::MAX.into()) as i32,
                minute,
            }
        } else {
            Self::Never
        }
    }

    /// The time of the day moved by some minutes, when the player starts the scenery at another hour.
    pub fn moved(self, minutes: i32) -> Self {
        const DAY: i64 = 24 * 60;
        match self {
            Self::At { hour, minute } if minutes != 0 => {
                let time =
                    (i64::from(hour) * 60 + i64::from(minute) + i64::from(minutes)).rem_euclid(DAY) as i32;
                Self::At {
                    hour: time / 60,
                    minute: time % 60,
                }
            }
            other => other,
        }
    }
}

/// What a memory cell has to hold for a launcher to go off. What isn't given isn't compared.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CellCheck {
    /// The name of the memory cell.
    pub cell: Name,
    /// Its text. A `*` in it stands for any end of it.
    pub text: Option<Name>,
    /// Its numbers.
    pub values: [Option<f64>; 2],
}

/// Sets events off when a vehicle or the camera comes near, at a time, or at a key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Launcher {
    /// Its name.
    pub node: Node,
    /// Where it is, in the world.
    pub position: DVec3,
    /// How near one has to be, metres. Negative: any distance does.
    pub radius: f64,
    /// The key or the radio message it waits for.
    pub trigger: Option<Trigger>,
    /// When it goes off by itself.
    pub timing: Timing,
    /// The event to set off.
    pub event: Option<Name>,
    /// The event to set off with shift held.
    pub shift_event: Option<Name>,
    /// What has to hold.
    pub condition: Option<CellCheck>,
    /// A train sets it off, not the camera.
    pub by_train: bool,
}

impl Launcher {
    pub(crate) fn read(node: Node, place: &Place, input: &mut Input<'_>) -> Self {
        let mut launcher = Self {
            node,
            position: place.point(input.point("the place of an event launcher")),
            radius: input.value("the radius of an event launcher"),
            ..Self::default()
        };
        input.next();
        launcher.trigger = Trigger::from_word(input);
        launcher.timing = Timing::from_number(input.value("the time of an event launcher"));
        launcher.event = some_name(input.name("the event of an event launcher"));
        input.next();
        // the second event may be left out
        if !matches!(input.word.as_str(), "end" | "condition" | "traintriggered") {
            launcher.shift_event = some_name(input.name_of_word("the second event of an event launcher"));
            input.next();
        }
        if input.is("condition") {
            launcher.condition = Some(CellCheck::read(input));
            input.next();
        }
        if input.is("traintriggered") {
            launcher.by_train = true;
            // the original takes this for the end and complains about the "end" after it
            if input.next() && !input.is("end") {
                input.put_back();
            }
        } else if !input.is("end") {
            // the original takes any word for the end
            let found = shown(&input.word);
            input.warning(format!(
                "expected \"end\" of an event launcher, found \"{found}\""
            ));
        }
        launcher
    }

    /// Goes off at a time of the day wherever the player is.
    pub fn is_global(&self) -> bool {
        self.radius < 0.0 && matches!(self.timing, Timing::At { .. })
    }
}

impl CellCheck {
    fn read(input: &mut Input<'_>) -> Self {
        let cell = input.name("the memory cell of a condition");
        let text = input.name("the text of a condition");
        let mut value = || {
            input.next();
            let number = leading_f64(&input.word).map(|(number, _)| number);
            (!input.is("*")).then(|| number.unwrap_or_default())
        };
        let values = [value(), value()];
        Self {
            cell,
            text: (&*text != "*").then_some(text),
            values,
        }
    }
}

/// A sound which comes from a place.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// The name, and in `range_max` how far it is heard, metres. Negative: everywhere.
    pub node: Node,
    /// Where it is, in the world.
    pub position: DVec3,
    /// The files, one of which is drawn; one file as a rule.
    pub files: Vec<Name>,
}

impl Sound {
    pub(crate) fn read(node: Node, place: &Place, input: &mut Input<'_>) -> Self {
        let position = place.point(input.point("the place of a sound"));
        let files = input.reader.names(&Breaks::COMMAS);
        input.skip_past("endsound");
        Self {
            node,
            position,
            files: files
                .into_iter()
                .map(|file| file.replace('\\', "/").into())
                .collect(),
        }
    }
}
