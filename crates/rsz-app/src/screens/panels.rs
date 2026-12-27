// SPDX-License-Identifier: MPL-2.0
//! Which panels lie over the picture during a drive and what is in them. The player's choice is kept in a file of its own beside the
//! settings.

use rsz_launcher_core::settings::{Section, Setting, SettingKind};
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::screens::pages::Page;
use crate::text::say;

/// The file in the folder of the settings.
const FILE: &str = "panels.json";
/// It never gets larger than this, bytes.
const LARGEST: u64 = 64 << 10;

/// The version of the file. Before the first one the driving aid was full for everybody.
const VERSION: u8 = 1;

/// How much of a panel there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Amount {
    /// Nothing.
    Off,
    /// The most important part.
    #[default]
    Short,
    /// All of it.
    Full,
}

impl Amount {
    const ALL: [Self; 3] = [Self::Off, Self::Short, Self::Full];

    /// What its key goes to next, as in the original: off, short, full.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Short,
            Self::Short => Self::Full,
            Self::Full => Self::Off,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Short => "short",
            Self::Full => "full",
        }
    }
}

/// The choice of the player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    /// The version of the file it was read from.
    #[serde(default)]
    pub version: u8,
    /// The driving aid.
    pub aid: Amount,
    /// The timetable.
    pub timetable: Amount,
    /// In the driving aid: the limits and the next signal.
    pub ahead: bool,
    /// The gradient.
    pub grade: bool,
    /// The throttle, the direction and the brakes.
    pub levers: bool,
    /// The pressures.
    pub pressures: bool,
    /// Voltages, current and force.
    pub engine: bool,
    /// The distance to the vehicle ahead, and what the train waits for.
    pub obstacle: bool,
    /// Vigilance, SHP and slipping wheels.
    pub alarms: bool,
    /// On the map: the overhead wire.
    pub map_wires: bool,
    /// Roads and waters.
    pub map_surroundings: bool,
    /// The names of switches and signals.
    pub map_names: bool,
    /// Nothing of the interface goes from place to place, only fades stay.
    pub still: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            version: VERSION,
            aid: Amount::Short,
            timetable: Amount::Short,
            ahead: true,
            grade: true,
            levers: true,
            pressures: true,
            engine: false,
            obstacle: true,
            alarms: true,
            map_wires: true,
            map_surroundings: true,
            map_names: true,
            still: false,
        }
    }
}

/// A switch of the page: the id and the keys of its name and its explanation.
type Row = (&'static str, &'static str, &'static str);

const SWITCHES: [Row; 11] = [
    ("panels.ahead", "panels.ahead", "panels.ahead_help"),
    ("panels.grade", "panels.grade", "panels.grade_help"),
    ("panels.levers", "panels.levers", "panels.levers_help"),
    ("panels.pressures", "panels.pressures", "panels.pressures_help"),
    ("panels.engine", "panels.engine", "panels.engine_help"),
    ("panels.obstacle", "panels.obstacle", "panels.obstacle_help"),
    ("panels.alarms", "panels.alarms", "panels.alarms_help"),
    ("panels.map_wires", "panels.map_wires", "panels.map_wires_help"),
    (
        "panels.map_surroundings",
        "panels.map_surroundings",
        "panels.map_surroundings_help",
    ),
    ("panels.map_names", "panels.map_names", "panels.map_names_help"),
    ("panels.still", "panels.still", "panels.still_help"),
];

impl Panels {
    /// As they were kept. What can't be read is as at first.
    pub fn load(dir: Option<&UserDir>) -> Self {
        let bytes = dir.and_then(|dir| dir.read(FILE, LARGEST).ok());
        let read = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let mut read: Self = read.unwrap_or_default();
        if read.version < VERSION {
            // nobody chose the full one: it was what everybody had
            if read.aid == Amount::Full {
                read.aid = Amount::Short;
            }
            read.version = VERSION;
        }
        read
    }

    /// Keeps them.
    pub fn save(&self, dir: Option<&UserDir>) {
        let Some(dir) = dir else { return };
        let written = serde_json::to_vec_pretty(self)
            .map_err(|error| error.to_string())
            .and_then(|bytes| dir.write(FILE, &bytes).map_err(|error| error.to_string()));
        if let Err(error) = written {
            tracing::warn!("the choice of the panels can't be saved: {error}");
        }
    }

    fn switch(&mut self, id: &str) -> Option<&mut bool> {
        Some(match id {
            "panels.ahead" => &mut self.ahead,
            "panels.grade" => &mut self.grade,
            "panels.levers" => &mut self.levers,
            "panels.pressures" => &mut self.pressures,
            "panels.engine" => &mut self.engine,
            "panels.obstacle" => &mut self.obstacle,
            "panels.alarms" => &mut self.alarms,
            "panels.map_wires" => &mut self.map_wires,
            "panels.map_surroundings" => &mut self.map_surroundings,
            "panels.map_names" => &mut self.map_names,
            "panels.still" => &mut self.still,
            _ => return None,
        })
    }
}

impl Page for Panels {
    fn section(&self) -> Section {
        let mut usual = Self::default();
        let amount = |id: &str, name, help, now: Amount, usual: Amount| Setting {
            id: id.to_owned(),
            name: say(name),
            help: say(help),
            kind: SettingKind::Choice {
                choices: Amount::ALL
                    .iter()
                    .map(|one| rsz_launcher_core::settings::Choice {
                        value: one.word().to_owned(),
                        name: say(match one {
                            Amount::Off => "panels.off",
                            Amount::Short => "panels.short",
                            Amount::Full => "panels.full",
                        }),
                    })
                    .collect(),
            },
            by_quality: false,
            advanced: false,
            value: now.word().into(),
            usual: usual.word().into(),
        };
        let mut settings = vec![
            amount("panels.aid", "panels.aid", "panels.aid_help", self.aid, usual.aid),
            amount(
                "panels.timetable",
                "panels.timetable",
                "panels.timetable_help",
                self.timetable,
                usual.timetable,
            ),
        ];
        let mut own = self.clone();
        settings.extend(SWITCHES.map(|(id, name, help)| Setting {
            id: id.to_owned(),
            name: say(name),
            help: say(help),
            kind: SettingKind::Switch,
            by_quality: false,
            advanced: false,
            value: own.switch(id).is_some_and(|on| *on).into(),
            usual: usual.switch(id).is_some_and(|on| *on).into(),
        }));
        Section {
            id: "panels".to_owned(),
            name: say("panels.title"),
            settings,
        }
    }

    fn set(&mut self, id: &str, value: &Json) -> bool {
        let amount = || {
            let word = value.as_str()?;
            Amount::ALL.into_iter().find(|one| one.word() == word)
        };
        match id {
            "panels.aid" => self.aid = amount().unwrap_or_default(),
            "panels.timetable" => self.timetable = amount().unwrap_or_default(),
            _ => {
                let Some(own) = self.switch(id) else { return false };
                *own = value.as_bool().unwrap_or(true);
            }
        }
        true
    }

    fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_of_the_page_can_be_changed_and_is_kept() {
        let mut panels = Panels::default();
        for setting in panels.section().settings {
            let other: Json = match &setting.kind {
                SettingKind::Switch => (!setting.value.as_bool().expect("yes or no")).into(),
                _ => "off".into(),
            };
            assert!(panels.set(&setting.id, &other), "{}", setting.id);
            let now = panels.section().settings;
            let same = now.iter().find(|one| one.id == setting.id).expect("it is there");
            assert_eq!(same.value, other, "{}", setting.id);
        }
        assert!(!panels.set("graphics.bloom", &true.into()));
        let folder = tempfile::tempdir().expect("a folder");
        let dir = UserDir::open(folder.path(), &[]).expect("a folder of the player");
        panels.save(Some(&dir));
        assert_eq!(Panels::load(Some(&dir)), panels);
        dir.write(FILE, b"{ nonsense").expect("a damaged file");
        assert_eq!(Panels::load(Some(&dir)), Panels::default());
        assert_eq!(Panels::load(None), Panels::default());
        // the full aid which everybody had goes away once, and stays when it is chosen
        dir.write(FILE, br#"{ "aid": "full", "grade": false }"#)
            .expect("an old file");
        let mut old = Panels::load(Some(&dir));
        assert_eq!((old.aid, old.grade), (Amount::Short, false));
        old.aid = Amount::Full;
        old.save(Some(&dir));
        assert_eq!(Panels::load(Some(&dir)).aid, Amount::Full);
    }

    #[test]
    fn the_key_goes_round_as_in_the_original() {
        assert_eq!(Amount::Off.next().next(), Amount::Full);
        assert_eq!(Amount::Full.next(), Amount::Off);
    }
}
