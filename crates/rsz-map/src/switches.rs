// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/scenenodegroups.cpp (assign_cross_switch, update_map), widgets/map_objects.h, widgets/map.cpp
//! The switches of a scenery with the events which throw them, and what else is worked from the map: level crossings and whatever
//! has a key.

use std::collections::{BTreeMap, HashMap, HashSet};

use rsz_core::glam::DVec3;
use rsz_core::{EventId, TrackId};
use rsz_scenery::{Action, Name, TrackKind, Trigger, Way};
use rsz_track::Network;

use crate::scan::Scan;
use crate::text::Label;

/// A switch.
#[derive(Clone, Debug, PartialEq)]
pub struct Switch {
    /// The track.
    pub track: TrackId,
    /// Its name.
    pub name: Option<Name>,
    /// Where its two ways part.
    pub points: DVec3,
    /// The middle of it.
    pub position: DVec3,
    /// The events which throw it and nothing else: onto the main path, and onto the branch.
    pub events: [Option<EventId>; 2],
}

/// How a switch stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwitchState {
    /// The path it is set to: 0 the main one, 1 the branch.
    pub set: u8,
    /// The blades are on their way.
    pub moving: bool,
    /// Somebody ran through it, and it isn't mended.
    pub run_through: bool,
    /// A vehicle is on it.
    pub occupied: bool,
}

impl SwitchState {
    /// As it is now.
    pub fn of(network: &Network, track: TrackId) -> Self {
        let state = network.state(track);
        Self {
            set: state.set & 1,
            moving: state.blades.moving(),
            run_through: state.run_through,
            occupied: !network.is_empty(track),
        }
    }

    /// How it stands, in words.
    pub fn label(self) -> Label {
        Label::new(match self {
            Self {
                run_through: true, ..
            } => "map.switch.run_through",
            Self { moving: true, .. } => "map.switch.moving",
            Self { set: 0, .. } => "map.switch.straight",
            _ => "map.switch.diverging",
        })
    }
}

/// A way over a slip switch.
#[derive(Clone, Debug, PartialEq)]
pub struct CrossWay {
    /// From which end to which: `ac`, `ad`, `bc` or `bd`.
    pub name: &'static str,
    /// The event which sets it.
    pub event: EventId,
    /// The path each of the four switches is set to then, as far as it is known.
    pub sets: [Option<u8>; 4],
}

impl CrossWay {
    /// The switches the way goes over, of the four by their places.
    pub fn goes_over(&self) -> impl Iterator<Item = usize> + '_ {
        self.name
            .bytes()
            .map(|letter| usize::from(letter.wrapping_sub(b'a')).min(3))
    }
}

/// Four switches which make one slip switch and are thrown together.
#[derive(Clone, Debug, PartialEq)]
pub struct CrossSwitch {
    /// The name they have in common.
    pub name: Name,
    /// The middle.
    pub position: DVec3,
    /// The switches, `a` to `d`.
    pub tracks: [TrackId; 4],
    /// The ways, `ac`, `ad`, `bc` and `bd`.
    pub ways: [CrossWay; 4],
}

/// What a control does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    /// Throws switches: the first event sets them straight, the second one to the branch.
    Switch,
    /// Opens and closes a level crossing, or something of the kind.
    Crossing,
    /// Sets one event off: a route, a signal, a call on the radio.
    Single,
}

/// Something the scenery lets a player work by a key.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    /// Its name.
    pub name: Name,
    /// Where it is.
    pub position: DVec3,
    /// What it does.
    pub kind: ControlKind,
    /// The events with their names. A single one has none at the second place.
    pub events: [Option<(EventId, Name)>; 2],
}

/// The rail switches of a scenery.
pub(crate) fn switches(network: &Network, scan: &Scan<'_>) -> Vec<Switch> {
    let throwing = throwing(scan);
    let mut found = Vec::new();
    for (index, track) in network.tracks().iter().enumerate() {
        if track.kind != TrackKind::Switch || track.way != Way::Rail {
            continue;
        }
        let event = |path: usize| {
            let name = track.name.as_deref()?;
            // the names the original looks for come first
            let named = scan
                .named(&format!("{name}{}", ["+", "-"][path]))
                .and_then(|event| event.id);
            named.or_else(|| throwing.get(&(name, path)).copied())
        };
        found.push(Switch {
            track: TrackId::from(index),
            name: track.name.clone(),
            points: track.path(0).end(0),
            position: track.middle,
            events: [event(0), event(1)],
        });
    }
    found
}

/// The events which only throw one track, by its name and the path. Of several the one with the shortest name, the others being
/// variants of it.
fn throwing<'e>(scan: &Scan<'e>) -> HashMap<(&'e str, usize), EventId> {
    let mut found: HashMap<(&str, usize), &crate::scan::ScanEvent<'_>> = HashMap::new();
    for event in &scan.events {
        let (Action::Switch { state, .. }, [target]) = (&event.event.action, &event.event.targets[..]) else {
            continue;
        };
        // of a name which is there twice the first one is called
        let is_first = scan
            .named(&event.event.name)
            .is_some_and(|first| first.id == event.id);
        if event.id.is_none() || !is_first || event.event.ignored {
            continue;
        }
        found
            .entry((target, (state & 1) as usize))
            .and_modify(|known| {
                if event.event.name.len() < known.event.name.len() {
                    *known = event;
                }
            })
            .or_insert(event);
    }
    found
        .into_iter()
        .filter_map(|(key, event)| Some((key, event.id?)))
        .collect()
}

const WAYS: [&str; 4] = ["ac", "ad", "bc", "bd"];

/// The slip switches: four switches called `<name>a` to `<name>d` (or `<name>_a`) with events called `<name>:ac` (or `<name>ac`).
pub(crate) fn cross_switches(network: &Network, scan: &Scan<'_>) -> Vec<CrossSwitch> {
    let mut known: BTreeMap<&str, [Option<TrackId>; 4]> = BTreeMap::new();
    for (index, track) in network.tracks().iter().enumerate() {
        let Some(name) = track.name.as_deref().filter(|_| track.kind == TrackKind::Switch) else {
            continue;
        };
        let Some(which) = name
            .bytes()
            .last()
            .filter(|letter| (b'a'..=b'd').contains(letter))
        else {
            continue;
        };
        let common = &name[..name.len() - 1];
        let common = common.strip_suffix('_').unwrap_or(common);
        if name.len() > 2 && !common.is_empty() {
            known.entry(common).or_default()[usize::from(which - b'a')] = Some(TrackId::from(index));
        }
    }
    let cross = |(name, tracks): (&str, [Option<TrackId>; 4])| {
        let [Some(a), Some(b), Some(c), Some(d)] = tracks else {
            return None;
        };
        let tracks = [a, b, c, d];
        let [Some(ac), Some(ad), Some(bc), Some(bd)] =
            WAYS.map(|way| cross_way(network, scan, name, way, tracks))
        else {
            return None;
        };
        let middles = tracks
            .iter()
            .filter_map(|track| network.track(*track))
            .map(|track| track.middle);
        Some(CrossSwitch {
            name: name.into(),
            position: middles.sum::<DVec3>() / 4.0,
            tracks,
            ways: [ac, ad, bc, bd],
        })
    };
    known.into_iter().filter_map(cross).collect()
}

fn cross_way(
    network: &Network,
    scan: &Scan<'_>,
    name: &str,
    way: &'static str,
    tracks: [TrackId; 4],
) -> Option<CrossWay> {
    let event = scan
        .named(&format!("{name}:{way}"))
        .or_else(|| scan.named(&format!("{name}{way}")))?;
    let Action::Multiple { children, .. } = &event.event.action else {
        return None;
    };
    let mut sets = [None; 4];
    // by the names of the events it sets off, as the original has it: "0" or "1" and a letter behind the name
    for child in children {
        let Some(end) = child.event.strip_prefix(name).filter(|end| end.len() <= 4) else {
            continue;
        };
        let last = |letter: char| end.rfind(letter);
        // the original takes `d` if there is no letter at all
        let which = ('a'..='d')
            .max_by_key(|letter| (last(*letter), *letter))
            .map_or(3, |letter| (letter as u8 - b'a') as usize);
        sets[which] = Some(u8::from(last('0') <= last('1')));
    }
    // and by what they do, which is surer
    for done in scan.follow(event.event) {
        if let Action::Switch { state, .. } = done.action {
            let thrown = tracks.map(|track| network.track(track).and_then(|track| track.name.as_ref()));
            for (set, name) in sets.iter_mut().zip(thrown) {
                if name.is_some_and(|name| done.targets.contains(name)) {
                    *set = Some((state & 1) as u8);
                }
            }
        }
    }
    Some(CrossWay {
        name: way,
        event: event.id?,
        sets,
    })
}

/// What the scenery lets a player work: launchers with two events, and those with one which have a key.
pub(crate) fn controls(scan: &Scan<'_>) -> Vec<Control> {
    let mut found = Vec::new();
    let mut known = HashSet::new();
    for launcher in &scan.launchers {
        let [first, second] = [&launcher.event, &launcher.shift_event].map(|name| {
            scan.named(name.as_ref()?)
                .and_then(|event| Some((event.id?, event.event)))
        });
        let throws = |event| {
            scan.follow(event)
                .iter()
                .any(|event| matches!(event.action, Action::Switch { .. }))
        };
        let kind = match (first, second) {
            (Some((_, first)), Some(_)) if first.name.contains(['-', '+', ':']) || throws(first) => {
                ControlKind::Switch
            }
            (Some(_), Some(_)) => ControlKind::Crossing,
            (Some(_), None) if matches!(launcher.trigger, Some(Trigger::Key { .. })) => ControlKind::Single,
            _ => continue,
        };
        let Some((id, event)) = first else { continue };
        // the same thing is often to be worked from several places, with a launcher at each
        let place = launcher.position.round().to_array().map(|part| part as i64);
        if !known.insert((id, place)) {
            continue;
        }
        let own_name = launcher
            .node
            .name
            .clone()
            .filter(|name| kind != ControlKind::Single && !name.is_empty());
        found.push(Control {
            name: own_name.unwrap_or_else(|| event.name.clone()),
            position: launcher.position,
            kind,
            events: [first, second].map(|event| event.map(|(id, event)| (id, event.name.clone()))),
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{World, switch, track};

    #[test]
    fn a_switch_has_the_events_which_throw_it_alone() {
        let mut text = switch("zw1", 0.0, 0.0) + &switch("zw2", 0.0, 100.0) + &switch("zw3", 0.0, 200.0);
        text += "event zw1- switch 0 zw1 1 endevent
            event zw1+ switch 0 zw1 0 endevent
            event all switch 0 zw1 0 endevent
            event zw2_p_slow switch 5 zw2 0 endevent
            event zw2_p switch 0 zw2 0 endevent
            event both switch 0 zw2|zw3 1 endevent";
        let world = World::read(&text);
        let program = world.events.program();
        let scan = Scan::new(&world.entries, program);
        let names: Vec<_> = switches(&world.network, &scan)
            .iter()
            .map(|switch| {
                switch.events.map(|event| {
                    event
                        .and_then(|event| program.event_name(event))
                        .map(|name| name.to_string())
                })
            })
            .collect();
        let named = |name: &str| Some(name.to_owned());
        assert_eq!(
            names,
            [
                [named("zw1+"), named("zw1-")],
                [named("zw2_p"), None],
                [None, None]
            ]
        );
        assert!(SwitchState::of(&world.network, TrackId(0)) == SwitchState::default());
    }

    #[test]
    fn a_slip_switch_is_four_switches_and_four_events() {
        let mut text = String::new();
        for (index, letter) in ["a", "b", "c", "d"].into_iter().enumerate() {
            text += &switch(&format!("rkp1_{letter}"), 0.0, index as f64 * 40.0);
            text += &switch(&format!("half_{letter}"), 50.0, index as f64 * 40.0);
            for state in [0, 1] {
                text += &format!("event rkp1_{letter}{state} switch 0 rkp1_{letter} {state} endevent ");
            }
        }
        text += "event rkp1:ac multiple 0 none rkp1_a0 rkp1_c1 endevent
            event rkp1ad multiple 0 none rkp1_a1 rkp1_d0 endevent
            event rkp1:bc multiple 0 none rkp1_b1 rkp1_c0 endevent
            event rkp1:bd multiple 0 none rkp1_b0 rkp1_d1 endevent
            event half:ac multiple 0 none rkp1_a0 endevent";
        let world = World::read(&text);
        let scan = Scan::new(&world.entries, world.events.program());
        let found = cross_switches(&world.network, &scan);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (&*found[0].name, found[0].tracks.map(|track| world.name(track))),
            ("rkp1", ["rkp1_a", "rkp1_b", "rkp1_c", "rkp1_d"])
        );
        assert_eq!(found[0].ways[0].sets, [Some(0), None, Some(1), None]);
        assert_eq!(found[0].ways[1].sets, [Some(1), None, None, Some(0)]);
        assert_eq!(found[0].ways[3].goes_over().collect::<Vec<_>>(), [1, 3]);
    }

    #[test]
    fn controls_are_launchers_with_two_events_or_a_key() {
        let mut text = track("t", [0.0, 0.0], [0.0, 100.0], "") + &switch("zw", 0.0, 100.0);
        text += "event zw_p switch 0 zw 0 endevent event zw_m switch 0 zw 1 endevent
            event up lights 0 x 0 endevent event down lights 0 x 1 endevent
            node -1 0 none eventlauncher 0 0 0 100 4 0 zw_p zw_m end
            node -1 0 gate eventlauncher 5 0 0 100 5 0 up down end
            node -1 0 gate eventlauncher 5 0 0 100 6 0 up down end
            node -1 0 route eventlauncher 6 0 0 100 7 0 down none end
            node -1 0 clock eventlauncher 0 0 0 -1 none 1003 up none end
            node -1 0 lost eventlauncher 0 0 0 100 8 0 nowhere none end";
        let world = World::read(&text);
        let found = controls(&Scan::new(&world.entries, world.events.program()));
        let known: Vec<_> = found
            .iter()
            .map(|control| (&*control.name, control.kind))
            .collect();
        assert_eq!(
            known,
            [
                ("zw_p", ControlKind::Switch),
                ("gate", ControlKind::Crossing),
                ("down", ControlKind::Single)
            ]
        );
        assert!(found[2].events[1].is_none());
    }
}
