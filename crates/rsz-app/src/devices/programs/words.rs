// SPDX-License-Identifier: MPL-2.0
//! What other programs ask and what they are told: JSON, an object to a line. `README.md` beside this file has it all with examples.

use rsz_input::{Command, Phase};
use rsz_physics::types::Faults;
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};

/// The version of the interface. It grows when something which was there changes, not when something is added.
pub const PROTOCOL: u32 = 1;
/// The longest line taken from a program, bytes.
pub const LONGEST: usize = 64 * 1024;

/// Something a program can read once or be told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// The name of the scenery and the version of the game.
    Scenery,
    /// The time, the date, the pace.
    Clock,
    /// The cab the player drives in.
    Drive,
    /// The vehicles with a driver.
    Trains,
    /// All vehicles.
    Vehicles,
    /// The tracks with a vehicle on them.
    Tracks,
    /// The insulated sections.
    Sections,
    /// The switches.
    Switches,
    /// The signals.
    Signals,
    /// The events of the scenery: their names, or those which run.
    Events,
    /// The words of the scenery to the player.
    Messages,
}

impl Topic {
    /// All of them.
    pub const ALL: [Self; 11] = [
        Self::Scenery,
        Self::Clock,
        Self::Drive,
        Self::Trains,
        Self::Vehicles,
        Self::Tracks,
        Self::Sections,
        Self::Switches,
        Self::Signals,
        Self::Events,
        Self::Messages,
    ];

    /// Its name in the lines.
    pub fn name(self) -> &'static str {
        match self {
            Self::Scenery => "scenery",
            Self::Clock => "clock",
            Self::Drive => "drive",
            Self::Trains => "trains",
            Self::Vehicles => "vehicles",
            Self::Tracks => "tracks",
            Self::Sections => "sections",
            Self::Switches => "switches",
            Self::Signals => "signals",
            Self::Events => "events",
            Self::Messages => "messages",
        }
    }
}

/// The part of a press a command stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stroke {
    /// Pressed and let go.
    #[default]
    Click,
    /// Pressed until it is let go.
    Press,
    /// Let go.
    Release,
}

impl Stroke {
    /// As the devices of the player give it.
    pub fn phases(self) -> &'static [Phase] {
        match self {
            Self::Click => &[Phase::Press, Phase::Release],
            Self::Press => &[Phase::Press],
            Self::Release => &[Phase::Release],
        }
    }
}

/// A fault an instructor makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Fault {
    DifferentialRelay,
    Control,
    Converter,
    Compressor,
    Camshaft,
    EmergencyBrake,
}

impl Fault {
    const ALL: [(Self, &'static str, Faults); 6] = [
        (
            Self::DifferentialRelay,
            "differential_relay",
            Faults::DIFFERENTIAL_RELAY,
        ),
        (Self::Control, "control", Faults::CONTROL),
        (Self::Converter, "converter", Faults::CONVERTER),
        (Self::Compressor, "compressor", Faults::COMPRESSOR),
        (Self::Camshaft, "camshaft", Faults::CAMSHAFT),
        (Self::EmergencyBrake, "emergency_brake", Faults::EMERGENCY_BRAKE),
    ];

    /// The faults of a list together.
    pub fn together(list: &[Self]) -> Faults {
        let bits = Self::ALL.iter().filter(|(fault, ..)| list.contains(fault));
        Faults(bits.fold(0, |all, (.., bit)| all | bit.0))
    }

    /// The names of those there are.
    pub fn names(faults: Faults) -> Vec<&'static str> {
        let there = Self::ALL.iter().filter(|(.., bit)| faults.0 & bit.0 != 0);
        there.map(|(_, name, _)| *name).collect()
    }
}

/// What a program asks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// The first line of all: the word from the file of the player, and what the program is called.
    Hello {
        /// The word.
        token: String,
        /// What the player reads.
        #[serde(default)]
        name: String,
    },
    /// Whether anybody is there.
    Ping,
    /// The commands there are.
    Commands,
    /// Reads something once.
    Get {
        /// What.
        what: Topic,
    },
    /// From now on tells of these, and of nothing else.
    Watch {
        /// What.
        what: Vec<Topic>,
        /// Seconds between two lines about the same.
        #[serde(default = "usual_pace")]
        every: f64,
    },
    /// A vehicle by its name; `*` is the one of the player.
    Vehicle {
        /// Its name.
        name: String,
    },
    /// Whether a track is taken.
    Track {
        /// Its name.
        name: String,
    },
    /// Whether an insulated section is taken.
    Section {
        /// Its name.
        name: String,
    },
    /// What a memory cell has.
    Cell {
        /// Its name.
        name: String,
    },
    /// A command for the cab the player sits in, as a key or a lever of a desk gives it.
    Command {
        /// Which one.
        name: Command,
        /// A press, or a part of one.
        #[serde(default)]
        phase: Stroke,
        /// The position, for a command which takes one.
        #[serde(default)]
        value: Option<f64>,
    },
    /// The lever for the power as a share, 0 to 1.
    Power {
        /// The share.
        share: f64,
    },
    /// Sets off an event of the scenery.
    Event {
        /// Its name.
        name: String,
    },
    /// An order for a driver of the computer, in the words of the sceneries.
    Order {
        /// The vehicle.
        vehicle: String,
        /// The order.
        text: String,
        /// Its numbers.
        #[serde(default)]
        values: [f64; 2],
    },
    /// Throws a switch.
    Switch {
        /// The name of its track.
        track: String,
        /// 0 straight on, 1 aside.
        path: u8,
    },
    /// Mends a switch which was run through.
    Mend {
        /// The name of its track.
        track: String,
    },
    /// Sets the clock; the date stays.
    Time {
        /// Since midnight.
        seconds: f64,
    },
    /// Another weather, by a METAR report or entries of a weather section.
    Weather {
        /// The report.
        text: String,
    },
    /// Lets the time stand, or go.
    Pause {
        /// It stands.
        on: bool,
    },
    /// How fast the time goes.
    Speed {
        /// 1 is usual.
        value: f64,
    },
    /// The radio-stop from the vehicle of the player.
    RadioStop,
    /// Breaks the equipment of a whole train. What isn't in the list is mended.
    Faults {
        /// A vehicle of it; `*` is the one of the player.
        vehicle: String,
        /// The faults.
        faults: Vec<Fault>,
    },
}

fn usual_pace() -> f64 {
    0.2
}

/// What is wrong with what a program asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wrong {
    /// For the program.
    pub code: String,
    /// For whoever writes it, in English.
    pub text: String,
}

impl Wrong {
    /// One with its text.
    pub fn new(code: &str, text: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            text: text.into(),
        }
    }
}

/// Reads a line. The number the program gave its question comes back with the answer, also when the rest makes no sense.
pub fn read(line: &str) -> (Json, Result<Ask, Wrong>) {
    let wrong = |error: serde_json::Error| Wrong::new("not_understood", error.to_string());
    if line.len() > LONGEST {
        let text = format!("a line has at most {LONGEST} bytes");
        return (Json::Null, Err(Wrong::new("too_long", text)));
    }
    let mut fields: Map<String, Json> = match serde_json::from_str(line) {
        Ok(fields) => fields,
        Err(error) => return (Json::Null, Err(wrong(error))),
    };
    let id = fields.remove("id").unwrap_or_default();
    // only what is short comes back
    let id = if id.is_number() || id.as_str().is_some_and(|id| id.len() <= 64) {
        id
    } else {
        Json::Null
    };
    (id, serde_json::from_value(Json::Object(fields)).map_err(wrong))
}

/// The line with an answer.
pub fn answer(id: &Json, answer: Result<Json, Wrong>) -> String {
    let mut line = match answer {
        Ok(Json::Object(fields)) => {
            let mut line = json!({"ok": true});
            if let Some(all) = line.as_object_mut() {
                all.extend(fields);
            }
            line
        }
        Ok(_) => json!({"ok": true}),
        Err(wrong) => json!({"ok": false, "error": wrong.code, "text": wrong.text}),
    };
    if !id.is_null() {
        line["id"] = id.clone();
    }
    line.to_string()
}

/// The line which tells of something watched.
pub fn tell(topic: Topic, what: &Json) -> String {
    json!({"tell": topic.name(), topic.name(): what}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn lines_are_read_with_their_numbers() {
        let (id, ask) = read(r#"{"id": 7, "do": "command", "name": "batterytoggle"}"#);
        assert_eq!(id, json!(7));
        assert_eq!(
            ask,
            Ok(Ask::Command {
                name: Command::BatteryToggle,
                phase: Stroke::Click,
                value: None
            })
        );
        let (_, ask) = read(r#"{"do": "watch", "what": ["drive", "events"]}"#);
        let what = vec![Topic::Drive, Topic::Events];
        assert_eq!(ask, Ok(Ask::Watch { what, every: 0.2 }));
        assert_eq!(read(r#"{"do": "radio_stop"}"#).1, Ok(Ask::RadioStop));
    }

    #[test]
    fn a_fault_is_named_and_keeps_its_number() {
        for line in [
            r#"{"id": "a", "do": "command", "name": "nosuchcommand"}"#,
            r#"{"id": "a", "do": "event"}"#,
            r#"{"id": "a", "do": "event", "name": "x", "nmae": "y"}"#,
            r#"{"id": "a", "do": "dance"}"#,
            r#"{"id": "a"}"#,
        ] {
            let (id, ask) = read(line);
            let wrong = ask.expect_err(line);
            assert_eq!((id, wrong.code.as_str()), (json!("a"), "not_understood"));
            let back: Json = serde_json::from_str(&answer(&json!("a"), Err(wrong))).unwrap();
            assert_eq!((&back["ok"], &back["id"]), (&json!(false), &json!("a")));
        }
        assert_eq!(read(&" ".repeat(LONGEST + 1)).1.unwrap_err().code, "too_long");
        assert_eq!(read("[1]").1.unwrap_err().code, "not_understood");
        assert_eq!(read(r#"{"id": [1], "do": "ping"}"#), (Json::Null, Ok(Ask::Ping)));
    }

    #[test]
    fn names_of_topics_and_faults_lead_back() {
        for topic in Topic::ALL {
            assert_eq!(
                serde_json::from_value::<Topic>(topic.name().into()).unwrap(),
                topic
            );
        }
        for (fault, name, bit) in Fault::ALL {
            assert_eq!(serde_json::from_value::<Fault>(name.into()).unwrap(), fault);
            assert_eq!(Fault::names(Fault::together(&[fault])), [name]);
            assert_eq!(Fault::together(&[fault]), bit);
        }
    }

    proptest! {
        #[test]
        fn garbage_is_only_not_understood(line in "([\\[{}\\]\",:0-9a-z]|\"do\":|\"get\"|\"what\"){0,60}") {
            let _ = read(&line);
        }
    }
}
