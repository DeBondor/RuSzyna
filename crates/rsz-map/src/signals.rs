// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/scenenodegroups.cpp (update_map), widgets/map_objects.h, widgets/map.cpp (semaphore_window)
//! The signals of a scenery, what they show, and the events which set them.

use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{EventId, InstanceId, MemCellId};
use rsz_events::Contents;
use rsz_scenery::{Action, Name};
use serde::{Deserialize, Serialize};

use crate::besides::Place;
use crate::scan::{Scan, ScanCell, ScanEvent};
use crate::text::Label;

/// The ends of the names of the memory cells of signals. The original knows only the first one.
const CELL_ENDS: [&str; 2] = ["_sem_mem", "_sem"];
/// A speed no train reaches, km/h: some templates write it for no limit.
const NO_LIMIT: f64 = 500.0;

/// What a signal shows, by its memory cell.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Aspect {
    /// Stop.
    Stop,
    /// Stop, and then go on with caution: an automatic block signal at stop, or a substitute signal.
    StopThenGo,
    /// Proceed.
    Go {
        /// The limit from the signal on, km/h.
        speed: Option<f64>,
        /// The next signal is at stop.
        to_stop: bool,
    },
    /// Shunting is forbidden. It binds no train.
    ShuntingStop,
    /// Shunting is permitted.
    Shunting,
    /// A warning disc of a level crossing.
    Crossing {
        /// Over the crossing, km/h. None: it is protected, go on. 0: stop before it.
        speed: Option<f64>,
    },
    /// The cell has nothing a signal has.
    Unknown,
}

/// The limit a number of a cell stands for.
pub(crate) fn limit(speed: f64) -> Option<f64> {
    (0.0..NO_LIMIT).contains(&speed).then_some(speed)
}

impl Aspect {
    /// By the text and the numbers of a memory cell.
    pub fn of(text: &str, [first, second]: [f64; 2]) -> Self {
        match text {
            "SetVelocity" if first == 0.0 && second != 0.0 => Self::StopThenGo,
            "SetVelocity" if first == 0.0 => Self::Stop,
            "SetVelocity" => Self::Go {
                speed: limit(first),
                to_stop: second == 0.0,
            },
            "ShuntVelocity" if first == 0.0 => Self::ShuntingStop,
            "ShuntVelocity" => Self::Shunting,
            "PointVelocity" => Self::Crossing { speed: limit(first) },
            "SetProximityVelocity" => Self::Crossing { speed: limit(second) },
            _ => Self::Unknown,
        }
    }

    /// By what a memory cell has.
    pub fn of_cell(contents: &Contents) -> Self {
        Self::of(&contents.text, contents.values)
    }

    /// Whether a train may not pass it, shunting or not.
    pub fn is_stop(self) -> bool {
        matches!(self, Self::Stop | Self::StopThenGo | Self::ShuntingStop)
    }

    /// Whether it is about shunting only.
    pub fn is_for_shunting(self) -> bool {
        matches!(self, Self::Shunting | Self::ShuntingStop)
    }

    /// What it says, in words.
    pub fn label(self) -> Label {
        match self {
            Self::Stop => Label::new("map.aspect.stop"),
            Self::StopThenGo => Label::new("map.aspect.stop_then_go"),
            Self::Go {
                speed: None,
                to_stop: false,
            } => Label::new("map.aspect.go"),
            Self::Go {
                speed: None,
                to_stop: true,
            } => Label::new("map.aspect.go_to_stop"),
            Self::Go {
                speed: Some(speed),
                to_stop: false,
            } => Label::new("map.aspect.go_at").with("speed", speed),
            Self::Go {
                speed: Some(speed),
                to_stop: true,
            } => Label::new("map.aspect.go_at_to_stop").with("speed", speed),
            Self::ShuntingStop => Label::new("map.aspect.shunting_stop"),
            Self::Shunting => Label::new("map.aspect.shunting"),
            Self::Crossing { speed: None } => Label::new("map.aspect.crossing_shut"),
            Self::Crossing { speed: Some(speed) } => {
                Label::new("map.aspect.crossing_open").with("speed", speed)
            }
            Self::Unknown => Label::new("map.aspect.unknown"),
        }
    }
}

/// An event which makes a signal show something.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalEvent {
    /// The event.
    pub event: EventId,
    /// Its name without that of the signal: `S10`, `Ms2`, `Sz`.
    pub name: String,
    /// What the signal shows after it, if the event says so at all.
    pub shows: Option<Aspect>,
}

/// A signal.
#[derive(Clone, Debug, PartialEq)]
pub struct Signal {
    /// Its name.
    pub name: Name,
    /// Where it stands.
    pub position: DVec3,
    /// The memory cell drivers read it from.
    pub cell: MemCellId,
    /// The models with its lamps.
    pub models: Vec<InstanceId>,
    /// What it can be made to show.
    pub events: Vec<SignalEvent>,
    /// Where the tracks lead past it, and which way it is for. Empty for one no track reads.
    pub places: Vec<Place>,
    /// Where it stands and which way it is for, by its model: for one no track reads. The drivers of the computer
    /// pass it by, but a person sees it.
    pub stands: Option<Place>,
    /// The way of the trains it is for, by its model: a unit vector in the world.
    pub(crate) facing: Option<DVec3>,
}

impl Signal {
    /// Where it is on the tracks: where it is read, or else where its model stands.
    pub fn place(&self) -> Option<&Place> {
        self.places.first().or(self.stands.as_ref())
    }
}

/// The signals, in the order of the scenery. Those which drivers read from the tracks (`is_read`) are found whatever the name of
/// their cell is.
pub(crate) fn find(scan: &Scan<'_>, is_read: impl Fn(MemCellId) -> bool) -> Vec<Signal> {
    let signal = |cell: &ScanCell<'_>| {
        let written = cell.cell.node.name.as_ref()?;
        let named = CELL_ENDS
            .iter()
            .find_map(|end| written.strip_suffix(end))
            .filter(|name| !name.is_empty());
        let is_signal = Aspect::of(&cell.cell.text, cell.cell.values) != Aspect::Unknown;
        let name = match named {
            // the original takes any cell with its end
            Some(name) if is_signal || written.ends_with(CELL_ENDS[0]) => name,
            _ if is_signal && is_read(cell.id) => written,
            _ => return None,
        };
        let models = scan.models_with(cell, name).into_iter();
        let models: Vec<_> = models
            .filter(|model| !continues(&model.model.node.name, name))
            .collect();
        // the templates have a signal which isn't turned for trains to -z: so do 338 of 339 read signals of two sceneries
        let turned = |angle: f32| DQuat::from_rotation_y(f64::from(angle).to_radians()) * DVec3::NEG_Z;
        Some(Signal {
            facing: models.first().map(|model| turned(model.model.angles.y)),
            stands: None,
            name: name.into(),
            position: cell.cell.position,
            cell: cell.id,
            models: models.iter().map(|model| model.id).collect(),
            events: events_of(scan, cell, written, name),
            places: Vec::new(),
        })
    };
    scan.cells.iter().filter_map(signal).collect()
}

/// Whether a name is that of another signal: `a10` starts with `a1`.
fn continues(name: &Option<Name>, start: &str) -> bool {
    let rest = name.as_deref().and_then(|name| name.strip_prefix(start));
    rest.is_some_and(|rest| rest.starts_with(|letter: char| letter.is_alphanumeric()))
}

fn events_of(scan: &Scan<'_>, cell: &ScanCell<'_>, written: &str, name: &str) -> Vec<SignalEvent> {
    let candidates = scan.events_with(cell, name);
    let rest = |event: &ScanEvent<'_>| event.event.name.strip_prefix(name).map(str::to_owned);
    let tails: Vec<String> = candidates.iter().filter_map(|event| rest(event)).collect();
    // the parts an event of the signal is made of are not for a person
    let part_of = |part: &ScanEvent<'_>| {
        !matches!(part.event.action, Action::Multiple { .. })
            && candidates.iter().any(|whole| match &whole.event.action {
                Action::Multiple { children, .. } => {
                    children.iter().any(|child| child.event == part.event.name)
                }
                _ => false,
            })
    };
    let mut found: Vec<SignalEvent> = Vec::new();
    for event in &candidates {
        let (Some(id), Some(tail)) = (event.id, rest(event)) else {
            continue;
        };
        let mut letters = tail.chars();
        let separator = letters.next();
        // the original shows whatever has no "sem" in it and at least two characters
        if tail.contains("sem") || tail.chars().count() < 2 || separator.is_none_or(char::is_alphanumeric) {
            continue;
        }
        // signs to read, not to set off
        if matches!(event.event.action, Action::GetValues | Action::PutValues { .. }) || part_of(event) {
            continue;
        }
        let after = letters.as_str();
        // "a-s1" does the work of "a_s1", and isn't to be called from outside
        if separator == Some('-') && tails.iter().any(|other| other.strip_prefix('_') == Some(after)) {
            continue;
        }
        let mut letters = after.chars();
        let shown = letters
            .next()
            .into_iter()
            .flat_map(char::to_uppercase)
            .chain(letters)
            .collect();
        if found.iter().any(|known| known.name == shown) {
            continue;
        }
        found.push(SignalEvent {
            event: id,
            name: shown,
            shows: shown_after(scan, event, written),
        });
    }
    found
}

/// What the cell of a signal has after an event, as far as the event alone tells.
fn shown_after(scan: &Scan<'_>, event: &ScanEvent<'_>, cell: &str) -> Option<Aspect> {
    scan.follow(event.event)
        .into_iter()
        .find_map(|event| match &event.action {
            Action::UpdateValues { values, .. } if event.targets.iter().any(|target| &**target == cell) => {
                let [first, second] = values.values;
                // a second number which isn't written doesn't say that the next one is at stop
                Some(Aspect::of(
                    values.text.as_ref()?,
                    [first?, second.unwrap_or(-1.0)],
                ))
            }
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::World;

    fn signals(text: &str) -> Vec<Signal> {
        let world = World::read(text);
        find(&Scan::new(&world.entries, world.events.program()), |_| true)
    }

    /// A signal as the templates of the sceneries write them, in a group as their includes make one.
    fn template(name: &str) -> String {
        format!(
            "group
            node -1 0 {name} model 1 0 2 0 semafor.t3d none lights 1 0 endmodel
            node -1 0 {name}_glowica model 1 0 2 0 semafor.t3d none endmodel
            node -1 0 {name}_sem_mem memcell 1 0 2 SetVelocity 0 0 none endmemcell
            event {name}_sem_info getvalues 0 {name}_sem_mem endevent
            event {name}_shp putvalues 0 none 1 0 2 CabSignal 0 0 endevent
            event {name}_s1 multiple 0 none {name}-s1 endevent
            event {name}-s1 multiple 0 {name}_sem_mem else {name}_sem_light1 {name}_sem_info_stop condition memcompare * 0 19 endevent
            event {name}_sem_light1 lights 0 {name} 1 0 endevent
            event {name}_sem_info_stop updatevalues 0 {name}_sem_mem SetVelocity 0 20 endevent
            event {name}_s13 multiple 0 none {name}_l13 {name}_sem_info_40 endevent
            event {name}_l13 lights 0 {name} 0 1 endevent
            event {name}_sem_info_40 updatevalues 0 {name}_sem_mem SetVelocity 40 0 endevent
            event {name}_ms2 updatevalues 0 {name}_sem_mem ShuntVelocity 40 0 endevent
            event {name}_uszk lights 0 {name} 0 0 endevent
            endgroup "
        )
    }

    #[test]
    fn a_signal_has_its_models_and_the_events_which_set_it() {
        let signals = signals(&(template("st_a1") + &template("st_a10")));
        assert_eq!(signals.len(), 2);
        let signal = &signals[0];
        assert_eq!(
            (&*signal.name, signal.position.z, signal.models.len()),
            ("st_a1", 2.0, 2)
        );
        let events: Vec<_> = signal
            .events
            .iter()
            .map(|event| (event.name.as_str(), event.shows))
            .collect();
        let slow = Aspect::Go {
            speed: Some(40.0),
            to_stop: true,
        };
        assert_eq!(
            events,
            [
                ("S1", Some(Aspect::StopThenGo)),
                ("S13", Some(slow)),
                ("Ms2", Some(Aspect::Shunting)),
                ("Uszk", None)
            ]
        );
    }

    #[test]
    fn signals_of_one_group_do_not_take_what_belongs_to_another() {
        // the same, but all in one group
        let text = format!("group {} {} endgroup", template("st_a1"), template("st_a10"))
            .replace("endgroup group", "");
        let signals = signals(&text);
        assert_eq!(
            signals
                .iter()
                .map(|signal| (signal.models.len(), signal.events.len()))
                .collect::<Vec<_>>(),
            [(2, 4); 2]
        );
    }

    #[test]
    fn a_cell_is_a_signal_by_its_name_or_because_drivers_read_it() {
        let text = "node -1 0 b_sem memcell 0 0 0 SetVelocity 0 0 none endmemcell
            node -1 0 heating_sem memcell 0 0 0 none 0 0 none endmemcell
            node -1 0 old_sem_mem memcell 0 0 0 none 0 0 none endmemcell
            node -1 0 disc memcell 0 0 0 ShuntVelocity 0 0 none endmemcell
            node -1 0 _sem memcell 0 0 0 SetVelocity 0 0 none endmemcell
            node -1 0 counter memcell 0 0 0 * 0 0 none endmemcell";
        let names: Vec<_> = signals(text)
            .iter()
            .map(|signal| signal.name.to_string())
            .collect();
        assert_eq!(names, ["b", "old", "disc", "_sem"]);
        let world = World::read(text);
        let unread = find(&Scan::new(&world.entries, world.events.program()), |_| false);
        assert_eq!(unread.len(), 2);
    }

    #[test]
    fn aspects_by_the_numbers_of_the_cell() {
        let go = |speed, to_stop| Aspect::Go { speed, to_stop };
        for (text, values, aspect) in [
            ("SetVelocity", [0.0, 0.0], Aspect::Stop),
            ("SetVelocity", [0.0, 20.0], Aspect::StopThenGo),
            ("SetVelocity", [-1.0, -1.0], go(None, false)),
            ("SetVelocity", [-1.0, 0.0], go(None, true)),
            ("SetVelocity", [100.0, -1.0], go(Some(100.0), false)),
            ("SetVelocity", [600.0, -1.0], go(None, false)),
            ("ShuntVelocity", [0.0, 0.0], Aspect::ShuntingStop),
            ("ShuntVelocity", [40.0, 0.0], Aspect::Shunting),
            (
                "PointVelocity",
                [20.0, 700.0],
                Aspect::Crossing { speed: Some(20.0) },
            ),
            (
                "SetProximityVelocity",
                [700.0, -1.0],
                Aspect::Crossing { speed: None },
            ),
            ("setvelocity", [0.0, 0.0], Aspect::Unknown),
        ] {
            assert_eq!(Aspect::of(text, values), aspect, "{text} {values:?}");
        }
        assert!(Aspect::Stop.is_stop() && !go(None, true).is_stop() && Aspect::Shunting.is_for_shunting());
    }
}
