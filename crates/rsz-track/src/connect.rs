// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp, world/switchjoints.h, scene/scene.cpp
//! Joining the tracks to one another by their ends, and the way from one onto the next.

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{TrackKind, Way};
use rsz_text::{Diagnostics, Location, Severity};

use crate::network::Network;
use crate::segment::{Division, Segment, Shape};
use crate::settings::Names;
use crate::state::{Link, RunOff, TrackState};
use crate::track::{Table, Track};

/// Ends nearer than that along each axis are one point, metres.
const TOUCH: f64 = 0.02;
/// How far a vehicle which ran off its track goes on, metres.
const RUN_OFF: f64 = 450.0;

impl Network {
    /// Joins everything, as the original does it: which of two candidates is joined depends on the order.
    pub(crate) fn join(
        &mut self,
        sources: &[&rsz_scenery::Track],
        names: &dyn Names,
        diagnostics: &Diagnostics,
    ) {
        // last to first
        for (index, source) in sources.iter().enumerate().rev() {
            self.bind(index, source, names, diagnostics);
            let state = &self.live[index];
            let free = |end: usize| state.links[0][end].is_none();
            let portal = (self.tracks[index].name.as_ref()).is_some_and(|name| name.starts_with('*'));
            self.tracks[index].portal = portal && free(0) && !free(1);
        }
        // the plain tracks are joined to the switches by now, a switch right after another one only here
        for index in 0..self.tracks.len() {
            if self.tracks[index].kind == TrackKind::Switch {
                self.join_switch(index);
            }
        }
    }

    /// Finds what a track refers to by name, and joins it if it is one which looks for its neighbours.
    fn bind(
        &mut self,
        index: usize,
        source: &rsz_scenery::Track,
        names: &dyn Names,
        diagnostics: &Diagnostics,
    ) {
        let name = source.node.name.as_deref().unwrap_or_default();
        let at = self.tracks[index].at.clone();
        let missing = |what: &str| {
            let at = at.clone().unwrap_or_else(|| Location::new("", 0));
            diagnostics.report(
                Severity::Error,
                at,
                format!("track \"{name}\": there is no {what}"),
            );
        };
        let track = &mut self.tracks[index];
        let events = &mut track.events;
        for number in 0..3 {
            for (list, given, hidden) in [
                (&mut events.driven[number], &source.events.driven[number], "event"),
                (&mut events.any[number], &source.events.any[number], "eventall"),
            ] {
                for event in given {
                    match names.event(event) {
                        Some(event) => list.push(event),
                        None => missing(&format!("event \"{event}\"")),
                    }
                }
                if self.settings.hidden_events && !name.is_empty() {
                    list.extend(names.event(&format!("{name}:{hidden}{number}")));
                }
            }
        }
        let standing = |lists: &[Vec<rsz_core::EventId>; 3]| {
            let both = lists[1].iter().chain(&lists[2]).copied();
            both.filter(|event| names.for_standing(*event)).collect()
        };
        events.standing_driven = standing(&events.driven);
        events.standing_any = standing(&events.any);
        if let Some(cell) = &source.friction_cell {
            track.friction_cell = names.cell(cell);
            if track.friction_cell.is_none() {
                missing(&format!("memory cell \"{cell}\""));
            }
        }
        match track.kind {
            TrackKind::Table => {
                let table = Table {
                    model: names.model(name),
                    joined: names.event(&format!("{name}:joined")),
                    done: names.event(&format!("{name}:done")),
                };
                track.table = Some(table);
                // without a model it is a derailer, which is shut
                if table.model.is_some() {
                    self.join_ends(index);
                }
            }
            TrackKind::Plain => self.join_ends(index),
            TrackKind::Switch => {
                track.forced = ["forced+", "forced-"].map(|what| names.event(&format!("{name}:{what}")));
            }
            TrackKind::Cross => {}
        }
    }

    /// Joins the free ends of a plain track or a turntable.
    pub(crate) fn join_ends(&mut self, index: usize) {
        for end in 0..2 {
            if self.live[index].links[0][end].is_some() {
                continue;
            }
            let point = self.tracks[index].paths[0].end(end);
            let Some((other, number)) = self.find_end(point, index) else {
                continue;
            };
            self.attach((index, 0, end), other, number);
            self.widen(index, end, other, number);
        }
    }

    /// Joins the free ends of a switch to other switches.
    fn join_switch(&mut self, index: usize) {
        for path in 0..2 {
            for end in 0..2 {
                if self.live[index].links[path][end].is_some() {
                    continue;
                }
                let point = self.tracks[index].paths[path].end(end);
                if let Some((other, number)) = self.find_end(point, index)
                    && self.tracks[other].kind == TrackKind::Switch
                {
                    self.attach((index, path, end), other, number);
                }
            }
        }
    }

    /// The first track which can be joined at a point, and the number of its end: 0 and 1 of the first path, 2 and 3 of the
    /// second one.
    fn find_end(&self, point: DVec3, but: usize) -> Option<(usize, usize)> {
        let here = |end: DVec3| {
            let away = (end - point).abs();
            away.x <= TOUCH && away.z <= TOUCH && away.y <= TOUCH
        };
        (self.ends.at(point).iter())
            .map(|other| *other as usize)
            .filter(|other| *other != but)
            .find_map(|other| {
                let (track, state) = (&self.tracks[other], &self.live[other]);
                // the ends of a crossing can be joined again and again
                let free = |number: usize| {
                    track.kind == TrackKind::Cross || state.links[number / 2][number % 2].is_none()
                };
                let number =
                    (track.ends().iter().enumerate()).position(|(number, end)| free(number) && here(*end))?;
                Some((other, number))
            })
    }

    /// Joins an end of a track to an end of another one, both ways.
    fn attach(&mut self, (index, path, end): (usize, usize, usize), other: usize, number: usize) {
        let (their_path, their_end) = (number / 2, number % 2);
        let link = |track: usize, path: usize, end: usize, start_is_one: bool| Link {
            track: TrackId::from(track),
            // both paths of a switch begin at its start, which a vehicle enters without going over to the second path
            path: if start_is_one && end == 0 { 0 } else { path as u8 },
            end: end as u8,
        };
        let (own_switch, their_switch) = [index, other]
            .map(|track| self.tracks[track].kind == TrackKind::Switch)
            .into();
        let theirs = link(other, their_path, their_end, their_switch);
        let own = link(index, path, end, own_switch);
        self.link(index, path, end, theirs);
        self.link(other, their_path, their_end, own);
    }

    pub(crate) fn link(&mut self, index: usize, path: usize, end: usize, link: Link) {
        let switch = self.tracks[index].kind == TrackKind::Switch;
        let links = &mut self.live[index].links;
        links[path][end] = Some(link);
        if switch && end == 0 {
            links[1 - path][end] = Some(link);
        }
    }

    /// Of two plain tracks with different profiles, the one which ends at the start of the other goes over to its profile.
    fn widen(&mut self, index: usize, end: usize, other: usize, number: usize) {
        let (own, their) = (&self.tracks[index], &self.tracks[other]);
        if own.kind != TrackKind::Plain || their.kind != TrackKind::Plain {
            return;
        }
        let (Some(look), Some(other_look)) = (&own.look, &their.look) else {
            return;
        };
        let same = own.width == their.width
            && own.bed_height() == their.bed_height()
            && look.width == other_look.width
            && look.slope == other_look.slope;
        if same {
            return;
        }
        match (end, number) {
            (0, 1) => self.tracks[other].widens = true,
            (1, 0) => self.tracks[index].widens = true,
            _ => {}
        }
    }

    /// The neighbour at an end of a path, and whether who goes over to it goes against its direction where it went along that
    /// of the path, or the other way round. Of a crossing the path is one of the ways over it, 0 to 5.
    pub fn onward(&self, track: TrackId, path: u8, end: u8) -> Option<(Link, bool)> {
        let owner = self.tracks.get(track.index())?;
        let (path, slot) = match owner.kind {
            TrackKind::Cross => way_end(owner.roads(), path, end)?,
            TrackKind::Switch => (usize::from(path & 1), usize::from(end & 1)),
            TrackKind::Plain | TrackKind::Table => (0, usize::from(end & 1)),
        };
        let link = self.live[track.index()].links[path][slot]?;
        Some((link, link.end == (end & 1)))
    }

    /// The way over a crossing for who comes onto it by the end `from` joins, to the left, to the right or straight on, as
    /// the driver of the original picks it.
    pub fn way_over(&self, crossing: TrackId, from: Link, turn: Turning) -> Option<Over> {
        let track = self
            .tracks
            .get(crossing.index())
            .filter(|track| track.kind == TrackKind::Cross)?;
        let entry = usize::from(from.path & 1) * 2 + usize::from(from.end & 1);
        let four = track.roads() == 4;
        // the numbers of the ways from 1, negative against their direction
        let way: [i8; 4] = match (turn, four) {
            (Turning::Left, true) => [5, 3, 4, 6],
            (Turning::Right, true) => [-4, -6, -3, -5],
            (Turning::Straight, true) => [1, -1, 2, -2],
            (Turning::Left, false) => [1, 3, 2, 1],
            (Turning::Right, false) => [-2, -1, -3, -2],
            (Turning::Straight, false) => [1, -1, 2, 1],
        };
        Over::from_number(way[entry])
    }

    /// Picks a way over a crossing for a driver who comes to it, by [`Track::route_weights`]. `unit` draws a number of 0 to 1.
    pub fn draw_way(&self, crossing: TrackId, unit: &mut dyn FnMut() -> f64) -> Option<Turning> {
        let track = self
            .track(crossing)
            .filter(|track| track.kind == TrackKind::Cross)?;
        let ways = [Turning::Left, Turning::Right, Turning::Straight];
        // over a crossing of three roads the drivers of the original only go to the left and to the right of it
        let ways = &ways[..track.roads() - 1];
        let odds = |way: usize| f64::from(track.route_weights[way].max(0.0));
        let total: f64 = (0..ways.len()).map(odds).sum();
        if total <= 0.0 {
            let way = (unit() * ways.len() as f64) as usize;
            return Some(ways[way.min(ways.len() - 1)]);
        }
        let mut draw = unit() * total;
        let mut last = None;
        for way in (0..ways.len()).filter(|way| odds(*way) > 0.0) {
            last = Some(ways[way]);
            draw -= odds(way);
            if draw < 0.0 {
                break;
            }
        }
        last
    }

    /// Adds a track past the end of a path which leads nowhere: one on which a vehicle derails, or a loop which brings a car
    /// or a boat back. Returns the link onto it.
    pub(crate) fn run_off(&mut self, track: TrackId, path: u8, end: u8) -> Option<Link> {
        let segment = self.tracks.get(track.index())?.path(path);
        let sign = if end == 0 { -1.0 } else { 1.0 };
        let cant = f64::from(segment.rolls()[usize::from(end & 1)].to_degrees());
        let off = RunOff {
            from: track,
            path,
            end: end & 1,
            start: segment.end(usize::from(end)),
            away: -segment.end_direction(usize::from(end)).normalize_or(DVec3::X),
            cant: sign * cant,
        };
        self.add_run_off(off)
    }

    /// The same of what was saved.
    pub(crate) fn add_run_off(&mut self, off: RunOff) -> Option<Link> {
        let first = self.tracks.len();
        let from = self.tracks.get(off.from.index())?;
        let (way, name) = (from.way, from.name.clone());
        let back = Link {
            track: off.from,
            path: if off.end == 0 { 0 } else { off.path },
            end: off.end,
        };
        let mut make = |shape: Shape, name| {
            let division = Division {
                raise_cant: self.settings.raise_cant,
                fidelity: self.settings.fidelity,
                ..Division::default()
            };
            let path = Segment::new(&shape, &division, &mut |_| ());
            let track = Track::beyond(way, path, name);
            let index = self.tracks.len();
            self.enter(index as u32, &track);
            self.live.push(TrackState {
                velocity: track.velocity,
                damage: track.damage,
                ..TrackState::default()
            });
            self.tracks.push(track);
            index
        };
        let start = off.start;
        if way == Way::Rail {
            let end = start + RUN_OFF * off.away;
            let index = make(
                Shape {
                    start,
                    controls: None,
                    end,
                    cant: [off.cant, 70.0],
                    step: 5.0,
                },
                Some("auto_null".into()),
            );
            self.link(index, 0, 0, back);
        } else {
            let out = 20.0 * off.away;
            let end = start + out + out;
            for (side, part) in [(1.0, "loopstart"), (-1.0, "loopfinish")] {
                // the vector turned by a quarter to that side
                let turned = DVec3::new(-side * out.z, out.y, side * out.x);
                make(
                    Shape {
                        start,
                        controls: Some([start + out, end + turned]),
                        end,
                        cant: [off.cant, 0.0],
                        step: 2.0,
                    },
                    Some(format!("{}:{part}", name.as_deref().unwrap_or_default()).into()),
                );
            }
            for (index, other) in [(first, first + 1), (first + 1, first)] {
                self.link(index, 0, 0, back);
                let other = TrackId::from(other);
                self.link(
                    index,
                    0,
                    1,
                    Link {
                        track: other,
                        path: 0,
                        end: 1,
                    },
                );
            }
        }
        self.added.push(off);
        let link = Link {
            track: TrackId::from(first),
            path: 0,
            end: 0,
        };
        // the original keeps it for the path the switch is set to, which needn't be that of the axle
        let slot = match self.tracks[off.from.index()].kind {
            TrackKind::Cross => way_end(self.tracks[off.from.index()].roads(), off.path, off.end)?,
            TrackKind::Switch => (usize::from(off.path & 1), usize::from(off.end)),
            _ => (0, usize::from(off.end)),
        };
        self.link(off.from.index(), slot.0, slot.1, link);
        Some(link)
    }

    /// Takes the tracks out which aren't of the scenery.
    pub(crate) fn forget_added(&mut self, loaded: usize) {
        while self.tracks.len() > loaded {
            let Some(track) = self.tracks.pop() else { break };
            let (low, high) = track.paths[0].bounds();
            self.near.remove_box(self.tracks.len() as u32, low, high);
        }
        self.live.truncate(loaded);
        self.moving.retain(|track| (*track as usize) < loaded);
    }

    /// Joins what is joined again: how the ends of the tracks meet, and the unevenness, which runs on from one to the next.
    pub(crate) fn relink(&mut self) {
        for index in 0..self.tracks.len() {
            self.share_joints(index);
        }
        self.settle_ground();
    }
}

/// Which way to go at a crossing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turning {
    /// To the left.
    Left,
    /// To the right.
    Right,
    /// Straight on.
    Straight,
}

/// A way over a crossing taken in a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Over {
    /// The way, 0 to 5: a path of the track.
    pub path: u8,
    /// Whether it is taken from its start to its end.
    pub forwards: bool,
}

impl Over {
    /// By the number the original has for it: the ways from 1, negative against their direction. None for 0.
    pub fn from_number(number: i8) -> Option<Self> {
        Some(Self {
            path: number.unsigned_abs().checked_sub(1)?,
            forwards: number > 0,
        })
    }

    /// The number the original has for it.
    pub fn number(self) -> i8 {
        let number = self.path as i8 + 1;
        if self.forwards { number } else { -number }
    }

    pub(crate) fn entry_end(self) -> usize {
        usize::from(!self.forwards)
    }
}

/// The place of the link of the track at an end of a way over a crossing. The second path of a crossing goes from its fourth
/// point to its third one.
fn way_end(roads: usize, way: u8, end: u8) -> Option<(usize, usize)> {
    // the start and the end of each way
    const FOUR: [[u8; 2]; 6] = [[0, 1], [2, 3], [1, 2], [2, 0], [0, 3], [3, 1]];
    const THREE: [[u8; 2]; 3] = [[0, 1], [2, 0], [1, 2]];
    let ways: &[[u8; 2]] = if roads == 4 { &FOUR } else { &THREE };
    let slot = usize::from(ways.get(usize::from(way))?[usize::from(end & 1)]);
    Some((slot / 2, slot % 2))
}
