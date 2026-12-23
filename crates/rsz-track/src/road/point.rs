// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadPoint.h, world/RoadPoint.cpp
//! A place on a road where something happens to the traffic, as a scenery describes it:
//!
//! ```text
//! node <max> <min> <name> crossing <position> [clearance <m>] [warning <m>] [stoplines yes|no] [memcell <name>] endcrossing
//! node <max> <min> <name> spawn <position> [interval <s>] [variation <0..1>] [velocity <km/h>] [count <n>]
//!     [node <max> <min> <name> dynamic <folder> <skin> <type> <path> <offset> <driver> <velocity> <load> [<load type>]
//!     enddynamic]... endspawn
//! node <max> <min> <name> despawn <position> [radius <m>] enddespawn
//! node <max> <min> <name> crosswalk <position> [length <m>] endcrosswalk
//! ```

use rsz_core::glam::DVec3;

use crate::num::clamp;
use crate::words::{Words, atoi, shown};

/// A vehicle a [`Spawn`] draws from. Where it is put and how it is driven is up to the point.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpawnVehicle {
    /// Where it is defined, in the folder of the vehicles.
    pub folder: String,
    /// Its skin.
    pub skin: String,
    /// The name of its files.
    pub kind: String,
    /// What it carries.
    pub load: i32,
    /// Of what kind.
    pub load_kind: String,
}

/// A point where vehicles appear.
#[derive(Clone, Debug, PartialEq)]
pub struct Spawn {
    /// Seconds from a vehicle to the next.
    pub interval: f32,
    /// The part of it which is drawn by lot, 0 to 1.
    pub variation: f32,
    /// The speed the vehicles appear with, and are told to keep, km/h.
    pub velocity: f32,
    /// How many vehicles of the point can be on the roads at a time.
    pub count: i32,
    /// What they are drawn from.
    pub vehicles: Vec<SpawnVehicle>,
}

/// What a point on a road is.
#[derive(Clone, Debug, PartialEq)]
pub enum RoadPointKind {
    /// A level crossing: vehicles stop before the rails while a train is near, or the scenery says so.
    Crossing {
        /// Along the road from the point to where the vehicles stop, metres.
        clearance: f32,
        /// How far along the rails a train which comes closes the crossing, metres.
        warning: f32,
        /// Lines are painted where the vehicles stop.
        stop_lines: bool,
        /// The memory cell the scenery tells the crossing by. None: `<name>:block`.
        cell: Option<String>,
    },
    /// Vehicles appear.
    Spawn(Spawn),
    /// Vehicles are taken away.
    Despawn {
        /// On the lanes which pass this close, metres.
        radius: f32,
    },
    /// A pedestrian crossing, painted across the road.
    Crosswalk {
        /// Along the road, metres.
        length: f32,
    },
}

/// A point on a road.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadPointDefinition {
    /// Where it is.
    pub position: DVec3,
    /// What it is.
    pub kind: RoadPointKind,
}

impl RoadPointDefinition {
    /// Whether nodes of a kind are read here.
    pub fn is_kind(kind: &str) -> bool {
        matches!(kind, "crossing" | "spawn" | "despawn" | "crosswalk")
    }

    /// Reads what an entry of a kind has up to its end, in the world moved by `offset`. The second value says what couldn't be read;
    /// the rest is read anyway. None: it isn't of such a kind.
    pub fn read(kind: &str, words: &[String], offset: DVec3) -> Option<(Self, Vec<String>)> {
        let mut words = Words::new(words);
        let point = Self::read_words(kind, &mut words, offset)?;
        Some((point, words.finish()))
    }

    pub(crate) fn read_words(kind: &str, words: &mut Words<'_>, offset: DVec3) -> Option<Self> {
        if !Self::is_kind(kind) {
            return None;
        }
        let position = words.point("the place") + offset;
        let kind = match kind {
            "crossing" => read_crossing(words),
            "spawn" => RoadPointKind::Spawn(read_spawn(words)),
            "despawn" => {
                let mut radius = 2.0;
                each(words, |property, words| {
                    let known = property == "radius";
                    if known {
                        radius = words.float("the radius");
                    }
                    known
                });
                RoadPointKind::Despawn {
                    radius: clamp(radius, 0.5, 50.0),
                }
            }
            _ => {
                let mut length = 4.0;
                each(words, |property, words| {
                    let known = property == "length";
                    if known {
                        length = words.float("the length");
                    }
                    known
                });
                RoadPointKind::Crosswalk {
                    length: clamp(length, 1.0, 20.0),
                }
            }
        };
        Some(Self { position, kind })
    }
}

/// Reads the properties one after another; `take` tells whether it knows one.
fn each(words: &mut Words<'_>, mut take: impl FnMut(&str, &mut Words<'_>) -> bool) {
    while let Some(property) = words.next() {
        if !take(&property, words) {
            words.problem(format!("unknown property \"{}\"", shown(&property)));
        }
    }
}

fn read_crossing(words: &mut Words<'_>) -> RoadPointKind {
    let (mut clearance, mut warning, mut stop_lines, mut cell) = (6.0, 800.0, true, None);
    each(words, |property, words| {
        match property {
            "clearance" => clearance = words.float("the clearance"),
            "warning" => warning = words.float("the warning"),
            "stoplines" => stop_lines = words.word("yes or no") != "no",
            "memcell" => cell = words.name("the name of a memory cell"),
            _ => return false,
        }
        true
    });
    RoadPointKind::Crossing {
        clearance: clamp(clearance, 1.0, 100.0),
        warning: clamp(warning, 50.0, 5000.0),
        stop_lines,
        cell,
    }
}

fn read_spawn(words: &mut Words<'_>) -> Spawn {
    let mut spawn = Spawn {
        interval: 20.0,
        variation: 0.5,
        velocity: 50.0,
        count: 6,
        vehicles: Vec::new(),
    };
    // of each vehicle, as the first sceneries with such points gave how many there are
    let mut copies = 0;
    let mut counted = false;
    each(words, |property, words| {
        match property {
            "interval" => spawn.interval = words.float("the interval"),
            "variation" => spawn.variation = words.float("the variation"),
            "velocity" => spawn.velocity = words.float("the speed"),
            "count" => {
                spawn.count = words.whole("the number of vehicles");
                counted = true;
            }
            "copies" => copies = words.whole("the number of vehicles"),
            "node" => spawn.vehicles.extend(read_vehicle(words)),
            _ => return false,
        }
        true
    });
    if !counted && copies > 0 {
        let kinds = i32::try_from(spawn.vehicles.len().max(1)).unwrap_or(i32::MAX);
        spawn.count = copies.saturating_mul(kinds);
    }
    spawn.interval = clamp(spawn.interval, 1.0, 3600.0);
    spawn.variation = clamp(spawn.variation, 0.0, 1.0);
    spawn.velocity = clamp(spawn.velocity, 5.0, 200.0);
    spawn.count = clamp(spawn.count, 1, 64);
    spawn
}

/// A vehicle as they are put in a scenery, after `node`.
fn read_vehicle(words: &mut Words<'_>) -> Option<SpawnVehicle> {
    for what in [
        "the range of the vehicle",
        "the range of the vehicle",
        "the name of the vehicle",
    ] {
        words.word(what);
    }
    let kind = words.word("a vehicle");
    let mut vehicle = SpawnVehicle::default();
    if kind == "dynamic" {
        vehicle.folder = words.file("the folder of the vehicle");
        vehicle.skin = words.file("the skin of the vehicle");
        vehicle.kind = words.file("the type of the vehicle");
    } else {
        words.problem(format!(
            "expected a vehicle, found a node of the type \"{}\"",
            shown(&kind)
        ));
    }
    // the path, the offset, the driver and the speed are up to the point; what is left is the load
    let mut rest = Vec::new();
    loop {
        match words.next() {
            Some(word) if word == "enddynamic" => break,
            Some(word) => rest.push(word),
            None => {
                words.problem("a vehicle isn't closed with \"enddynamic\"");
                break;
            }
        }
    }
    vehicle.load = rest.get(4).map_or(0, |load| atoi(load)).max(0);
    if let Some(kind) = rest.get(5).filter(|_| vehicle.load > 0) {
        vehicle.load_kind.clone_from(kind);
    }
    (!vehicle.kind.is_empty()).then_some(vehicle)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn read(kind: &str, text: &str) -> (RoadPointKind, usize) {
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        let (point, problems) = RoadPointDefinition::read(kind, &words, DVec3::ZERO).unwrap();
        assert_eq!(point.position, DVec3::new(1.0, 2.0, 3.0));
        (point.kind, problems.len())
    }

    #[test]
    fn points_are_read() {
        let crossing = RoadPointKind::Crossing {
            clearance: 6.0,
            warning: 5000.0,
            stop_lines: false,
            cell: Some("c1".into()),
        };
        assert_eq!(
            read("crossing", "1 2 3 warning 9000 stoplines no memcell C1"),
            (crossing, 0)
        );
        assert_eq!(
            read("despawn", "1 2 3 radius 0"),
            (RoadPointKind::Despawn { radius: 0.5 }, 0)
        );
        assert_eq!(
            read("crosswalk", "1 2 3 width 4"),
            (RoadPointKind::Crosswalk { length: 4.0 }, 2)
        );
        assert!(RoadPointDefinition::read("road", &[], DVec3::ZERO).is_none());
    }

    #[test]
    fn a_spawn_point_with_its_vehicles() {
        let (kind, problems) = read(
            "spawn",
            "1 2 3 interval 30 velocity 70 copies 2 \
             node -1 0 none dynamic Cars\\Small red small none 0 headdriver 50 0 enddynamic \
             node -1 0 none dynamic vans white van none 0 headdriver 50 4 parcels enddynamic",
        );
        let RoadPointKind::Spawn(spawn) = kind else {
            panic!()
        };
        assert_eq!(
            (problems, spawn.interval, spawn.velocity, spawn.count),
            (0, 30.0, 70.0, 4)
        );
        assert_eq!(spawn.vehicles[0].folder, "cars/small");
        let van = SpawnVehicle {
            folder: "vans".into(),
            skin: "white".into(),
            kind: "van".into(),
            load: 4,
            load_kind: "parcels".into(),
        };
        assert_eq!(spawn.vehicles[1], van);
        // one left open, and what isn't a vehicle
        let (kind, problems) = read(
            "spawn",
            "1 2 3 node -1 0 none model x enddynamic node -1 0 none dynamic a b c",
        );
        let RoadPointKind::Spawn(spawn) = kind else {
            panic!()
        };
        assert_eq!((spawn.vehicles.len(), problems, spawn.count), (1, 2, 6));
    }

    proptest! {
        #[test]
        fn garbage_makes_no_panic(kind in "(crossing|spawn|despawn|crosswalk)", words in prop::collection::vec(
            "(node|dynamic|enddynamic|count|copies|interval|clearance|-?[0-9]{1,12}|nan|[a-z]{0,4})", 0..40,
        )) {
            let point = RoadPointDefinition::read(&kind, &words, DVec3::ZERO);
            if let Some((RoadPointDefinition { kind: RoadPointKind::Spawn(spawn), .. }, _)) = point {
                prop_assert!((1..=64).contains(&spawn.count));
            }
        }
    }
}
