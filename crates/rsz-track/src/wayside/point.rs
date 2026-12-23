// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackPointDefinition.h, world/TrackPointDefinition.cpp
//! A point of the train protection beside a track, as a scenery describes it: an SHP resonator, a balise group of the ETCS.
//!
//! ```text
//! node <max> <min> <name> trackpoint <x> <y> <z> [track <name>] [facing along|against|both] [system <name>] [kind <kind>]
//!     [memcell <name>] [signal <name>] [data <key> <value>]... [event <name>] [eventalong <name>] [eventagainst <name>]
//!     [eventif any|read] [model <file> <skin> [offset <x> <y> <z>] [rotation <x> <y> <z>] [scale <x> <y> <z>] endmodel]
//!     endtrackpoint
//! ```

use std::fmt::Write;

use rsz_core::glam::DVec3;
use rsz_protection::{AtpSystem, CellContent, Telegram, TelegramContent};

use crate::words::{Words, shown};

/// Which trains read a point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Facing {
    /// All.
    #[default]
    Both,
    /// Those going to the end of the path of the track.
    Along,
    /// Those going to its start.
    Against,
}

impl Facing {
    /// The name in a scenery.
    pub fn name(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Along => "along",
            Self::Against => "against",
        }
    }

    /// The facing of the name.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Both, Self::Along, Self::Against]
            .into_iter()
            .find(|facing| facing.name() == name)
    }

    /// Whether a train reads the point: one going to the end of the path (`along`), or to its start.
    pub fn is_read(self, along: bool) -> bool {
        match self {
            Self::Both => true,
            Self::Along => along,
            Self::Against => !along,
        }
    }
}

/// The model put at a point, turned to the trains it faces as a signal is.
#[derive(Clone, Debug, PartialEq)]
pub struct PointModel {
    /// The file.
    pub file: String,
    /// The skin; `none` for the one of the model.
    pub skin: String,
    /// Metres: `x` to the right of the trains, `y` up, `z` towards them.
    pub offset: DVec3,
    /// Degrees about those axes.
    pub rotation: DVec3,
    /// How much larger than it is made.
    pub scale: DVec3,
}

impl Default for PointModel {
    fn default() -> Self {
        Self {
            file: String::new(),
            skin: "none".into(),
            offset: DVec3::ZERO,
            rotation: DVec3::ZERO,
            scale: DVec3::ONE,
        }
    }
}

/// A point of the train protection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackPoint {
    /// Where it lies, in the world. It is put on the axis of its track, where that is nearest.
    pub position: DVec3,
    /// The track it lies on; none: the nearest one, within [`super::REACH`].
    pub track: Option<String>,
    /// The trains which read it.
    pub facing: Facing,
    /// What it belongs to.
    pub system: AtpSystem,
    /// What it is within its system; empty for one with a single kind.
    pub kind: String,
    /// The memory cell which switches it: its text `off` switches the point off, `hide` hides its model as well.
    pub cell: Option<String>,
    /// The signal it stands before.
    pub signal: Option<String>,
    /// What it tells the trains, as its system takes it.
    pub data: Vec<(String, String)>,
    /// The event set off as a train goes over it, whichever way.
    pub event: Option<String>,
    /// The event of a train going to the end of the path.
    pub event_along: Option<String>,
    /// The event of a train going to its start.
    pub event_against: Option<String>,
    /// The events are only for a train whose protection has read the point.
    pub event_if_read: bool,
    /// Its model.
    pub model: Option<PointModel>,
}

impl TrackPoint {
    /// Reads what an entry has between `trackpoint` and `endtrackpoint`, in the world moved by `offset`. The second value says
    /// what couldn't be read; the rest is read anyway.
    pub fn read(words: &[String], offset: DVec3) -> (Self, Vec<String>) {
        let mut words = Words::new(words);
        let point = Self::read_words(&mut words, offset);
        (point, words.finish())
    }

    pub(crate) fn read_words(words: &mut Words<'_>, offset: DVec3) -> Self {
        let mut point = Self {
            position: words.point("the place") + offset,
            ..Self::default()
        };
        while let Some(property) = words.next() {
            match property.as_str() {
                "track" => point.track = words.name("the name of a track"),
                "facing" => {
                    let name = words.word("a facing");
                    match Facing::named(&name) {
                        Some(facing) => point.facing = facing,
                        None => words.problem(format!(
                            "expected both, along or against for the facing, found \"{}\"",
                            shown(&name)
                        )),
                    }
                }
                "system" => {
                    let name = words.word("a system");
                    match AtpSystem::named(&name) {
                        Some(system) => point.system = system,
                        None => words.problem(format!(
                            "expected shp or etcs for the system, found \"{}\"",
                            shown(&name)
                        )),
                    }
                }
                "kind" => point.kind = words.word("a kind"),
                "memcell" => point.cell = words.name("the name of a memory cell"),
                "signal" => point.signal = words.name("the name of a signal"),
                "event" => point.event = words.name("the name of an event"),
                "eventalong" => point.event_along = words.name("the name of an event"),
                "eventagainst" => point.event_against = words.name("the name of an event"),
                "eventif" => {
                    let when = words.word("a condition of the events");
                    if when != "any" && when != "read" {
                        words.problem(format!(
                            "expected any or read for the condition of the events, found \"{}\"",
                            shown(&when)
                        ));
                    }
                    point.event_if_read = when == "read";
                }
                "data" => {
                    let key = words.word("a key of the data");
                    let value = words.next_kept().unwrap_or_default().to_owned();
                    point.data.push((key, value));
                }
                "model" => point.model = Some(read_model(words)),
                _ => words.problem(format!("unknown property \"{}\"", shown(&property))),
            }
        }
        point
    }

    /// Written as a scenery has it, from the kind of the node to the end, in a place whose offset is `offset`.
    pub fn to_text(&self, offset: DVec3) -> String {
        let vector = |vector: DVec3| format!("{} {} {}", vector.x, vector.y, vector.z);
        let mut text = format!("trackpoint {}", vector(self.position - offset));
        // writing to a string can't fail
        let mut add = |keyword: &str, value: &str| {
            if !value.is_empty() {
                let _ = write!(text, " {keyword} {value}");
            }
        };
        let known = |name: &Option<String>| name.clone().unwrap_or_default();
        add("track", &known(&self.track));
        add("facing", self.facing.name());
        add("system", self.system.name());
        add("kind", &self.kind);
        add("memcell", &known(&self.cell));
        add("signal", &known(&self.signal));
        for (key, value) in &self.data {
            // without the one or the other the next keyword would be taken for it
            if key.is_empty() || value.is_empty() {
                continue;
            }
            let quoted = value.contains([' ', '\t']);
            let value = if quoted {
                format!("\"{value}\"")
            } else {
                value.clone()
            };
            add(&format!("data {key}"), &value);
        }
        add("event", &known(&self.event));
        add("eventalong", &known(&self.event_along));
        add("eventagainst", &known(&self.event_against));
        if self.event_if_read {
            add("eventif", "read");
        }
        if let Some(model) = self.model.as_ref().filter(|model| !model.file.is_empty()) {
            let skin = if model.skin.is_empty() {
                "none"
            } else {
                &model.skin
            };
            let (offset, rotation, scale) =
                (vector(model.offset), vector(model.rotation), vector(model.scale));
            let look = format!(
                "{} {skin} offset {offset} rotation {rotation} scale {scale} endmodel",
                model.file
            );
            add("model", &look);
        }
        text.push_str(" endtrackpoint");
        text
    }

    /// The names of the events set off as a train goes over it to the end of the path (`along`) or to its start, whose
    /// protection has read the point or not.
    pub fn events(&self, along: bool, read: bool) -> impl Iterator<Item = &str> {
        let directed = if along {
            &self.event_along
        } else {
            &self.event_against
        };
        [&self.event, directed]
            .into_iter()
            .filter(move |_| read || !self.event_if_read)
            .flatten()
            .map(String::as_str)
    }

    /// What it tells a train going over it to the end of the path (`along`) or to its start. `cell` is what its memory cell has
    /// now, and `content` what it tells within its system.
    pub fn telegram(
        &self,
        name: &str,
        along: bool,
        cell: Option<CellContent>,
        content: TelegramContent,
    ) -> Telegram {
        Telegram {
            content,
            point: name.to_owned(),
            kind: self.kind.clone(),
            signal: self.signal.clone().unwrap_or_default(),
            data: self.data.iter().cloned().collect(),
            cell,
            along,
        }
    }
}

fn read_model(words: &mut Words<'_>) -> PointModel {
    let mut model = PointModel {
        file: words.word("the file of the model"),
        skin: words.word("the skin of the model"),
        ..PointModel::default()
    };
    if model.skin.is_empty() {
        model.skin = "none".into();
    }
    loop {
        match words.next().as_deref() {
            Some("endmodel") => return model,
            Some("offset") => model.offset = words.point("the offset of the model"),
            Some("rotation") => model.rotation = words.point("the rotation of the model"),
            Some("scale") => model.scale = words.point("the scale of the model"),
            Some(other) => words.problem(format!("unknown property \"{}\" of the model", shown(other))),
            None => {
                words.problem("the model isn't closed with \"endmodel\"");
                return model;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_scenery::Scenery;
    use rsz_text::{Diagnostics, MemoryFiles};

    use super::*;
    use crate::words::{Described, describe};

    /// A point as the scenery reader and this one read it together, and how many faults they told.
    fn read(entry: &str) -> (TrackPoint, usize) {
        let mut files = MemoryFiles::default();
        files.insert("scenery/test.scn", format!("node -1 0 p1 {entry}\n"));
        let diagnostics = Diagnostics::default();
        let scenery = Scenery::read(&files, "test.scn", &Default::default(), &diagnostics).unwrap();
        let point = describe(&scenery.entries[0], &diagnostics, |kind, words, offset| {
            (kind == "trackpoint").then(|| TrackPoint::read_words(words, offset))
        });
        let Some(Described { name, what, .. }) = point else {
            panic!("{:?}", scenery.entries[0])
        };
        assert_eq!(name.as_deref(), Some("p1"));
        (what, diagnostics.len())
    }

    fn some(name: &str) -> Option<String> {
        Some(name.to_owned())
    }

    #[test]
    fn the_defaults_are_an_shp_point_both_ways_on_the_nearest_track() {
        let (point, faults) = read("trackpoint 10.5 2 -300.25 endtrackpoint");
        assert_eq!(faults, 0);
        let position = DVec3::new(10.5, 2.0, -300.25);
        assert_eq!(
            point,
            TrackPoint {
                position,
                ..TrackPoint::default()
            }
        );
        assert_eq!((point.facing, point.system), (Facing::Both, AtpSystem::Shp));
    }

    #[test]
    fn all_properties_are_read_and_written_the_same() {
        let (point, faults) = read(
            "trackpoint 1 2 3 track t_12 facing against system shp kind main memcell sem_a signal A_12 data nid_c 51 \
             data Speed 40 data text \"Roboty na torze\" event p_any eventalong p_along eventagainst p_against eventif read \
             model wayside/magnet.t3d none offset 0.1 0 0 rotation 0 180 0 scale 1 1.5 1 endmodel endtrackpoint",
        );
        assert_eq!(faults, 0);
        assert_eq!(
            (&point.track, point.facing, &*point.kind),
            (&some("t_12"), Facing::Against, "main")
        );
        assert_eq!((&point.cell, &point.signal), (&some("sem_a"), &some("a_12")));
        // keys are read as the names of the scenery are, the values as they are written
        assert_eq!(point.data[1], ("speed".to_owned(), "40".to_owned()));
        assert_eq!(point.data[2].1, "Roboty na torze");
        assert_eq!(point.data.len(), 3);
        assert_eq!(point.event, some("p_any"));
        assert_eq!(
            (&point.event_along, &point.event_against),
            (&some("p_along"), &some("p_against"))
        );
        assert!(point.event_if_read);
        let model = point.model.as_ref().unwrap();
        assert_eq!(model.file, "wayside/magnet.t3d");
        assert_eq!(model.offset, DVec3::new(0.1, 0.0, 0.0));
        assert_eq!(model.rotation, DVec3::new(0.0, 180.0, 0.0));
        assert_eq!(model.scale, DVec3::new(1.0, 1.5, 1.0));

        assert_eq!(read(&point.to_text(DVec3::ZERO)), (point.clone(), 0));
        assert_eq!(
            read(&point.to_text(DVec3::ONE)).0.position,
            DVec3::new(0.0, 1.0, 2.0)
        );
    }

    #[test]
    fn what_is_empty_is_not_written() {
        let data = [("nid_c", "51"), ("", "lost"), ("text", ""), ("speed", "40")];
        let point = TrackPoint {
            position: DVec3::new(1.0, 2.0, 3.0),
            cell: some("sem_a"),
            data: data.map(|(key, value)| (key.into(), value.into())).to_vec(),
            event: some("p_any"),
            model: Some(PointModel::default()),
            ..TrackPoint::default()
        };
        let (again, faults) = read(&point.to_text(DVec3::ZERO));
        assert_eq!(faults, 0);
        assert_eq!(again.data, [point.data[0].clone(), point.data[3].clone()]);
        assert_eq!((again.event, again.cell), (point.event, point.cell));
        assert_eq!(again.model, None);
    }

    #[test]
    fn what_can_not_be_read_is_told_and_the_rest_is_read() {
        let (point, faults) = read(
            "trackpoint 0 0 0 facing sideways system lzb colour memcell none track none signal none endtrackpoint",
        );
        assert_eq!(faults, 3);
        assert_eq!(point, TrackPoint::default());
        // a model left open ends with the entry
        let (open, faults) = read("trackpoint 0 0 0 model a.t3d none scale 2 2 2 endtrackpoint");
        assert_eq!(faults, 1);
        assert_eq!(open.model.unwrap().scale, DVec3::splat(2.0));
    }

    #[test]
    fn the_trains_which_read_a_point() {
        let read = [Facing::Both, Facing::Along, Facing::Against]
            .map(|facing| [facing.is_read(true), facing.is_read(false)]);
        assert_eq!(read, [[true, true], [true, false], [false, true]]);
    }

    #[test]
    fn what_a_point_tells_a_train() {
        let data = [("speed", "40"), ("distance", "1000")];
        let point = TrackPoint {
            kind: "distant".into(),
            signal: some("k1"),
            data: data.map(|(key, value)| (key.into(), value.into())).to_vec(),
            ..TrackPoint::default()
        };
        let telegram = point.telegram("p1", false, None, TelegramContent::Shp);
        assert_eq!(telegram.system(), AtpSystem::Shp);
        assert_eq!(
            [&telegram.point, &telegram.kind, &telegram.signal],
            ["p1", "distant", "k1"]
        );
        assert_eq!(telegram.data["distance"], "1000");
        assert!(!telegram.along && telegram.cell.is_none());
    }

    #[test]
    fn the_events_of_a_point() {
        let events = |point: &TrackPoint, along, read| -> Vec<String> {
            point.events(along, read).map(str::to_owned).collect()
        };
        let mut point = TrackPoint::default();
        assert!(events(&point, true, true).is_empty());
        point.event = some("any");
        point.event_against = some("back");
        assert_eq!(events(&point, true, false), ["any"]);
        assert_eq!(events(&point, false, false), ["any", "back"]);
        point.event_if_read = true;
        assert!(events(&point, false, false).is_empty());
        assert_eq!(events(&point, false, true).len(), 2);
    }
}
