// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/etcstrackside.h, vehicle/etcstrackside.cpp
//! The track side of the ETCS made up of a scenery: what a balise group of level 1 tells a train and what the radio block centre of
//! level 2 sends it. Both are worked out of the route set ahead of the train as it is at the moment: the speeds of the tracks and of
//! the speed signs, the signals with what their memory cells show, the gradients. A scenery needs nothing of the ETCS but its balise
//! groups for it.

use std::borrow::Cow;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, MemCellId, TrackId};
use rsz_protection::etcs::{EtcsLevel, EtcsMessage, GradientStep, LevelTransition, SpeedStep};
use rsz_protection::{AtpSystem, CellContent, Telegram, TelegramContent};
use rsz_scenery::TrackKind;

use super::balise::{self, BaliseContent, MARKER, Shunting};
use super::point::TrackPoint;
use super::route::{Ask, RouteEvent, RouteFacts, RouteSign, SIGNAL_NEAR, SIGNAL_SEARCH, nearest_sample};
use super::table::{Pass, TrackPoints};
use crate::network::Network;
use crate::num::clamp;
use crate::segment::Segment;

/// A place so near an end of its track is at that end, metres.
const END: f64 = 0.5;
/// The most tracks a walk goes over: a ring of tracks of no length can't hold it up.
const MOST_TRACKS: usize = 10_000;
/// The same of one step of a walk by metres.
const MOST_STEPS: usize = 64;
/// The most samples of a path.
const MOST_SAMPLES: f64 = 100_000.0;

/// What an event ahead tells who reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Told<'a> {
    /// The command: the text of a sign, or of the memory cell it reads.
    pub command: Cow<'a, str>,
    /// Its two numbers.
    pub values: [f64; 2],
    /// Where the sign or the memory cell stands.
    pub position: DVec3,
    /// It is read from a memory cell: a signal, not a sign.
    pub from_cell: bool,
}

/// How the track side reads the signs and the signals of a scenery.
pub trait Signs {
    /// What an event of a track tells at the moment. None for one which isn't for reading.
    fn sign(&self, event: EventId) -> Option<Told<'_>>;

    /// The events a `multiple` sets off, in their order: older crossing warning discs hang on one. None by default.
    fn children(&self, event: EventId) -> Vec<EventId> {
        let _ = event;
        Vec::new()
    }

    /// A memory cell by its name, in lower case.
    fn cell_named(&self, name: &str) -> Option<Told<'_>> {
        let _ = name;
        None
    }

    /// What a memory cell has.
    fn cell(&self, cell: MemCellId) -> Option<CellContent> {
        let _ = cell;
        None
    }
}

/// A scenery without signs.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoSigns;

impl Signs for NoSigns {
    fn sign(&self, _event: EventId) -> Option<Told<'_>> {
        None
    }
}

/// A place on the tracks and the way a train goes from there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoutePlace {
    /// The track.
    pub track: TrackId,
    /// The path of a switch the train is on. None: the one it is set to.
    pub path: Option<u8>,
    /// From the start of the path, metres.
    pub distance: f64,
    /// To the end of the path, or to its start.
    pub forwards: bool,
}

/// A stretch of a track the route set goes along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteStretch {
    /// The track.
    pub track: TrackId,
    /// The path of a switch. None: the one it is set to.
    pub path: Option<u8>,
    /// Along the path, where the route comes onto it, metres.
    pub from: f64,
    /// Along the path, where the route leaves it, metres.
    pub to: f64,
    /// Along the route, from the place it was asked for from to where the stretch starts, metres.
    pub start: f64,
}

impl RouteStretch {
    /// How long it is, metres.
    pub fn length(&self) -> f64 {
        (self.to - self.from).abs()
    }
}

impl RoutePlace {
    fn way(&self) -> f64 {
        if self.forwards { 1.0 } else { -1.0 }
    }

    fn turned(self) -> Self {
        Self {
            forwards: !self.forwards,
            ..self
        }
    }

    /// To the end of the path, metres.
    fn room(&self, path: &Segment) -> f64 {
        let room = if self.forwards {
            path.length() - self.distance
        } else {
            self.distance
        };
        room.max(0.0)
    }
}

/// The distance along a path of its place nearest to a point, to a metre.
fn distance_on(path: &Segment, point: DVec3) -> f64 {
    let length = path.length();
    let steps = clamp(length.ceil(), 1.0, MOST_SAMPLES);
    let mut best = (path.point_at(0.0).distance(point), 0.0);
    for sample in 1..=steps as u32 {
        let distance = length * f64::from(sample) / steps;
        let away = path.point_at(distance).distance(point);
        if away < best.0 {
            best = (away, distance);
        }
    }
    best.1
}

/// The place of a route nearest to a point beside the tracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteNearest {
    /// The way the train goes.
    pub place: RoutePlace,
    /// Along the route from the place it was looked for from, metres: ahead positive, behind negative.
    pub shift: f64,
}

impl Network {
    fn route_path(&self, track: TrackId, path: Option<u8>) -> Option<&Segment> {
        let owner = self.track(track)?;
        let path = match owner.kind {
            TrackKind::Switch => path.map_or(self.state(track).set, |path| path & 1),
            TrackKind::Cross => path.unwrap_or(0),
            _ => 0,
        };
        Some(owner.path(path))
    }

    /// Where a route goes on past the end of its track. None: there it ends. It doesn't go over crossings of roads.
    fn route_onward(&self, at: &RoutePlace) -> Option<RoutePlace> {
        let path = at.path.unwrap_or(self.state(at.track).set);
        let (link, turns) = self.onward(at.track, path, u8::from(at.forwards))?;
        let next = self
            .track(link.track)
            .filter(|next| next.kind != TrackKind::Cross)?;
        let forwards = at.forwards != turns;
        // from behind the path it came off, from the points the way the switch is set
        let path = (next.kind == TrackKind::Switch && !forwards).then_some(link.path);
        let length = self.route_path(link.track, path)?.length();
        Some(RoutePlace {
            track: link.track,
            path,
            distance: if forwards { 0.0 } else { length },
            forwards,
        })
    }

    /// The stretches of the route set ahead of a place, with the switches as they are set now, as far as `reach` metres or to the end
    /// of the tracks.
    pub fn route_ahead(&self, place: RoutePlace, reach: f64) -> Vec<RouteStretch> {
        let mut stretches = Vec::new();
        let mut gone = 0.0;
        let mut next = Some(place);
        while let Some(at) = next
            && stretches.len() < MOST_TRACKS
            && let Some(path) = self.route_path(at.track, at.path)
        {
            let run = clamp(reach - gone, 0.0, at.room(path));
            stretches.push(RouteStretch {
                track: at.track,
                path: at.path,
                from: at.distance,
                to: at.distance + at.way() * run,
                start: gone,
            });
            gone += run;
            next = (gone < reach - 1e-6).then(|| self.route_onward(&at)).flatten();
        }
        stretches
    }

    /// The stretches of a route from a place over the track of a name, as far as `reach` metres: the switches it goes onto from
    /// their points are set the way which leads to the track, those past it as they are set now. None: no way leads there.
    pub fn route_via(&self, place: RoutePlace, via: &str, reach: f64) -> Option<Vec<RouteStretch>> {
        let mut search = Search {
            network: self,
            via,
            reach,
            budget: 4096,
            stretches: Vec::new(),
        };
        (!via.is_empty() && search.walk(place, 0.0, false)).then_some(search.stretches)
    }

    /// The place of the route nearest to a point, such as the memory cell of a signal: a signal stands where its cell does, which
    /// needn't be on the track of its event. `at` is the place of that track nearest to the point; where that is an end of the
    /// track, the search goes on over the tracks past it, `reach` metres at most.
    pub fn nearest_on_route(&self, at: RoutePlace, point: DVec3, reach: f64) -> RouteNearest {
        let stays = RouteNearest {
            place: at,
            shift: 0.0,
        };
        let Some(path) = self.route_path(at.track, at.path) else {
            return stays;
        };
        let (at_start, at_end) = (at.distance < END, at.distance > path.length() - END);
        let (ahead, behind) = if at.forwards {
            (at_end, at_start)
        } else {
            (at_start, at_end)
        };
        if !ahead && !behind {
            return stays;
        }
        let mut found = Vec::new();
        if behind {
            found = self.sample_route(at.turned(), reach);
            found.reverse();
            for (_, place) in &mut found {
                *place = place.turned();
            }
        }
        let origin = found.len();
        found.push((path.point_at(at.distance), at));
        if ahead {
            found.extend(self.sample_route(at, reach));
        }
        let points: Vec<DVec3> = found.iter().map(|(point, _)| *point).collect();
        let nearest = nearest_sample(&points, origin, point);
        RouteNearest {
            place: found[nearest].1,
            // the samples are a metre apart
            shift: nearest as f64 - origin as f64,
        }
    }

    /// The points of the route each metre from a place, and where they are.
    fn sample_route(&self, at: RoutePlace, reach: f64) -> Vec<(DVec3, RoutePlace)> {
        let mut samples = Vec::new();
        let mut at = at;
        // gone to where the walk came onto the track
        let mut entered = 0.0;
        for metre in 1..=clamp(reach, 0.0, 10_000.0) as u32 {
            let gone = f64::from(metre);
            for step in 0.. {
                let Some(room) = self.route_path(at.track, at.path).map(|path| at.room(path)) else {
                    return samples;
                };
                if gone - entered <= room {
                    break;
                }
                entered += room;
                match self.route_onward(&at) {
                    Some(next) if step < MOST_STEPS => at = next,
                    _ => return samples,
                }
            }
            let place = RoutePlace {
                distance: at.distance + at.way() * (gone - entered),
                ..at
            };
            let Some(path) = self.route_path(place.track, place.path) else {
                return samples;
            };
            samples.push((path.point_at(place.distance), place));
        }
        samples
    }

    /// The point of a route so many metres from its start. None past its end.
    pub fn route_point(&self, stretches: &[RouteStretch], distance: f64) -> Option<DVec3> {
        let stretch = stretches
            .iter()
            .find(|stretch| (-1e-6..=stretch.length() + 1e-6).contains(&(distance - stretch.start)))?;
        let way = if stretch.to >= stretch.from { 1.0 } else { -1.0 };
        let along = stretch.from + way * clamp(distance - stretch.start, 0.0, stretch.length());
        Some(self.route_path(stretch.track, stretch.path)?.point_at(along))
    }

    /// Along a route from its start to its place on a track nearest to a point, metres. None where the route doesn't go there.
    pub fn route_distance(&self, stretches: &[RouteStretch], track: TrackId, point: DVec3) -> Option<f64> {
        stretches
            .iter()
            .filter(|stretch| stretch.track == track)
            .find_map(|stretch| {
                let at = distance_on(self.route_path(track, stretch.path)?, point);
                let (low, high) = (stretch.from.min(stretch.to), stretch.from.max(stretch.to));
                (at >= low - END && at <= high + END).then(|| stretch.start + (at - stretch.from).abs())
            })
    }

    /// Whether a route goes over the track of a name, in any case.
    pub fn route_goes_over(&self, stretches: &[RouteStretch], name: &str) -> bool {
        stretches.iter().any(|stretch| self.is_named(stretch.track, name))
    }

    fn is_named(&self, track: TrackId, name: &str) -> bool {
        let known = self.track(track).and_then(|track| track.name.as_deref());
        known.is_some_and(|known| known.eq_ignore_ascii_case(name))
    }
}

/// How far a route goes, metres.
pub fn route_length(stretches: &[RouteStretch]) -> f64 {
    stretches.last().map_or(0.0, |last| last.start + last.length())
}

/// The search for a route over a track, with the stretches of the one tried.
struct Search<'a> {
    network: &'a Network,
    via: &'a str,
    reach: f64,
    /// Of the stretches looked at, so that a web of switches ends.
    budget: usize,
    stretches: Vec<RouteStretch>,
}

impl Search<'_> {
    /// Goes on from a place `gone` metres from the start. True once the route goes over the track.
    fn walk(&mut self, mut at: RoutePlace, mut gone: f64, mut passed: bool) -> bool {
        while self.budget > 0 {
            self.budget -= 1;
            let Some(path) = self.network.route_path(at.track, at.path) else {
                break;
            };
            let run = clamp(self.reach - gone, 0.0, at.room(path));
            self.stretches.push(RouteStretch {
                track: at.track,
                path: at.path,
                from: at.distance,
                to: at.distance + at.way() * run,
                start: gone,
            });
            passed |= self.network.is_named(at.track, self.via);
            gone += run;
            if gone >= self.reach - 1e-6 {
                break;
            }
            let Some(next) = self.network.route_onward(&at) else {
                break;
            };
            let is_switch = self
                .network
                .track(next.track)
                .is_some_and(|next| next.kind == TrackKind::Switch);
            if !passed && is_switch && next.forwards {
                // from its points: each path is tried
                let kept = self.stretches.len();
                for path in [0, 1] {
                    let taken = RoutePlace {
                        path: Some(path),
                        ..next
                    };
                    if self.walk(taken, gone, false) {
                        return true;
                    }
                    self.stretches.truncate(kept);
                }
                return false;
            }
            at = next;
        }
        passed
    }
}

/// All that the track side of the ETCS goes by.
#[derive(Clone, Copy)]
pub struct Trackside<'a> {
    /// The tracks as they are now.
    pub network: &'a Network,
    /// The points of the train protection.
    pub points: &'a TrackPoints,
    /// The signs and the signals.
    pub signs: &'a dyn Signs,
}

impl Trackside<'_> {
    /// The event of a track as it is read: itself, or of a crossing warning disc of the older templates, whose `multiple` on the
    /// track sets off the reading of its cell and its lamps, that reading (Ir-1b § 2 ust. 8).
    fn read(&self, event: EventId) -> Option<Told<'_>> {
        self.signs.sign(event).or_else(|| {
            let discs = ["SetProximityVelocity", "PointVelocity"];
            (self.signs.children(event).into_iter())
                .filter_map(|child| self.signs.sign(child))
                .find(|told| told.from_cell && discs.contains(&&*told.command))
        })
    }

    /// The signals and the speeds of a track for the way the train goes, between where it is and `to`, `gone` metres from the start.
    fn events_of(&self, at: &RoutePlace, to: f64, gone: f64) -> Vec<RouteEvent> {
        let network = self.network;
        let (Some(track), Some(path)) = (network.track(at.track), network.route_path(at.track, at.path))
        else {
            return Vec::new();
        };
        let (low, high) = (at.distance.min(to), at.distance.max(to));
        let mut found = Vec::new();
        for event in &track.events.driven[if at.forwards { 2 } else { 1 }] {
            let Some(told) = self.read(*event) else { continue };
            let Some(mut route_event) = RouteEvent::of(&told.command, told.values, 0.0) else {
                continue;
            };
            let speed = matches!(route_event.sign, RouteSign::Speed(_));
            // a limit announced by a sign isn't a crossing warning disc, and a cell gives no limit of a section
            if (told.command == "SetProximityVelocity" && !told.from_cell) || (speed && told.from_cell) {
                continue;
            }
            // a signal is where its memory cell is, by the route: past the end of the track of its event, if it stands there
            let on_track = distance_on(path, told.position);
            if on_track < low - END || on_track > high + END {
                continue;
            }
            let there = RoutePlace {
                distance: on_track,
                ..*at
            };
            let shift = network
                .nearest_on_route(there, told.position, SIGNAL_SEARCH)
                .shift;
            let place = gone + (on_track - at.distance).abs() + shift;
            // one which stands behind the start of the walk is passed already
            if place >= -END {
                route_event.at = place.max(0.0);
                found.push(route_event);
            }
        }
        found.sort_by(|a, b| a.at.total_cmp(&b.at));
        found
    }

    /// Takes the stretch of a track the route goes along into the facts.
    fn take_track(&self, facts: &mut RouteFacts, at: &RoutePlace, to: f64, gone: f64) {
        let network = self.network;
        let (Some(track), Some(path)) = (network.track(at.track), network.route_path(at.track, at.path))
        else {
            return;
        };
        facts.track_speeds.push(SpeedStep {
            start: gone,
            speed: network.velocity(at.track).max(0.0),
        });
        let taken = at.path.unwrap_or(network.state(at.track).set);
        if track.kind == TrackKind::Switch && taken > 0 {
            facts.diverging_switches.push(gone);
        }
        let run = (to - at.distance).abs();
        if run > 1.0 {
            // in whole per mille: a new gradient only where it changes
            let rise = path.point_at(to).y - path.point_at(at.distance).y;
            let gradient = (rise / run * 1000.0).round();
            if facts
                .gradients
                .last()
                .is_none_or(|last| last.gradient != gradient)
            {
                facts.gradients.push(GradientStep {
                    start: gone,
                    gradient,
                });
            }
        }
        facts.events.extend(self.events_of(at, to, gone));
        let (low, high) = (at.distance.min(to), at.distance.max(to));
        let markers = self.points.on(at.track).filter(|(_, point)| {
            point.point.system == AtpSystem::Etcs
                && point.point.kind == MARKER
                && point.is_read(at.forwards)
                && point.distance >= low - END
                && point.distance <= high + END
        });
        facts.events.extend(markers.map(|(_, point)| RouteEvent {
            at: gone + (point.distance - at.distance).abs(),
            sign: RouteSign::Marker,
        }));
        // the track the head is on holds the train itself
        if gone > 0.0 && !network.is_empty(at.track) {
            facts.events.push(RouteEvent {
                at: gone,
                sign: RouteSign::Occupied,
            });
        }
        facts.events.sort_by(|a, b| a.at.total_cmp(&b.at));
    }

    /// The events of the tracks behind a place whose memory cells stand ahead of it.
    fn take_behind(&self, facts: &mut RouteFacts, start: &RoutePlace) {
        let mut back = start.turned();
        let Some(path) = self.network.route_path(start.track, start.path) else {
            return;
        };
        let mut behind = back.room(path);
        for _ in 0..MOST_TRACKS {
            if behind >= SIGNAL_SEARCH {
                break;
            }
            let Some(next) = self.network.route_onward(&back) else {
                break;
            };
            back = next;
            let Some(path) = self.network.route_path(back.track, back.path) else {
                break;
            };
            let length = path.length();
            // gone along the way the train goes: from its farther end to the nearer one
            let along = RoutePlace {
                distance: if back.forwards { length } else { 0.0 },
                ..back.turned()
            };
            facts
                .events
                .extend(self.events_of(&along, back.distance, -(behind + length)));
            behind += length;
        }
        facts.events.sort_by(|a, b| a.at.total_cmp(&b.at));
    }

    /// Goes along the route set ahead of a place and tells what it found.
    pub fn facts(&self, place: RoutePlace, ask: &Ask) -> RouteFacts {
        let mut facts = RouteFacts::default();
        self.take_behind(&mut facts, &place);
        let mut gone = 0.0;
        let mut at = place;
        for _ in 0..MOST_TRACKS {
            let Some(path) = self.network.route_path(at.track, at.path) else {
                break;
            };
            let run = clamp(ask.reach - gone, 0.0, at.room(path));
            self.take_track(&mut facts, &at, at.distance + at.way() * run, gone);
            gone += run;
            // past a signal at stop beyond that of the group, and for the radio block centre past an occupied track, nothing is told
            let ended = facts.events.iter().any(|event| {
                (event.at_stop() && !event.lets_on() && event.at >= SIGNAL_NEAR)
                    || (ask.radio && event.sign == RouteSign::Occupied)
            });
            if ended || gone >= ask.reach - 1e-6 {
                break;
            }
            let Some(next) = self.network.route_onward(&at) else {
                break;
            };
            at = next;
        }
        facts.length = gone;
        facts
    }

    /// What the route set ahead allows.
    pub fn authority(&self, place: RoutePlace, ask: &Ask) -> EtcsMessage {
        match self.network.route_path(place.track, place.path) {
            Some(_) => self.facts(place, ask).message(ask),
            None => EtcsMessage::default(),
        }
    }

    /// What the radio block centre sends a train whose head is `ahead` metres before the place of its antenna: many blocks, many
    /// kilometres, past a signal at stop which lets the train on after it stopped.
    pub fn radio_message(&self, place: RoutePlace, ahead: f64) -> EtcsMessage {
        let ask = Ask {
            ahead,
            reach: 8000.0,
            signals: 8,
            radio: true,
            ..Ask::default()
        };
        EtcsMessage {
            from_radio: true,
            ..self.authority(place, &ask)
        }
    }

    /// How far ahead the signal of a balise group at a place is, metres, while it shows stop.
    pub fn group_signal_at_stop(&self, place: RoutePlace) -> Option<f64> {
        let ask = Ask {
            reach: SIGNAL_NEAR,
            group: true,
            ..Ask::default()
        };
        self.facts(place, &ask).own_signal_at_stop()
    }

    /// The crossing warning disc a balise group names as its signal, read from its memory cell (`<disc>_sem_mem` of the templates of
    /// the discs), wherever the scenery has the event the trains read it by.
    fn bound_disc(&self, disc: &str, place: RoutePlace) -> Option<RouteEvent> {
        let told = self.signs.cell_named(&format!("{disc}_sem_mem"))?;
        let mut event = RouteEvent::of(&told.command, told.values, 0.0)?;
        if !matches!(event.sign, RouteSign::CrossingDisc { .. }) {
            return None;
        }
        // to where the route goes nearest to the cell
        let stretches = self.network.route_ahead(place, 2.0 * SIGNAL_NEAR);
        let mut nearest = (f64::MAX, None);
        for stretch in &stretches {
            let Some(at) = self
                .network
                .route_distance(&stretches, stretch.track, told.position)
            else {
                continue;
            };
            let point = self.network.route_point(&stretches, at);
            if let Some(away) = point
                .map(|point| point.distance(told.position))
                .filter(|away| *away < nearest.0)
            {
                nearest = (away, Some(at));
            }
        }
        event.at = nearest.1.filter(|at| *at < SIGNAL_NEAR)?;
        Some(event)
    }

    /// What a balise group read at a place tells the train: the level transition, the announcements of its data, with the variant its
    /// memory cell selects (`variant`, empty for none) and those of the tracks the route set ahead goes over, and at a signal the
    /// authority of the route.
    pub fn balise_message(
        &self,
        group: &TrackPoint,
        place: RoutePlace,
        ask: &Ask,
        variant: &str,
    ) -> EtcsMessage {
        let mut in_force = vec![variant];
        let mut route = None;
        for variant in balise::variants(group) {
            let Some(track) = balise::route_variant_track(variant) else {
                continue;
            };
            let route = route.get_or_insert_with(|| self.network.route_ahead(place, ask.reach));
            if self.network.route_goes_over(route, track) {
                in_force.push(variant);
            }
        }
        let mut content = BaliseContent::read(group, in_force);
        let near = Ask {
            reach: SIGNAL_NEAR,
            ..*ask
        };
        // a train in the national system takes the authority before the border of level 1
        let mut message = if content.authority {
            let ask = Ask {
                release_speed: content.release_speed,
                overlap: content.overlap,
                group: true,
                ..*ask
            };
            self.authority(place, &ask)
        } else {
            EtcsMessage::default()
        };
        if content.crossing_disc {
            // the disc the group belongs to, else the first one along the route ahead of it
            let bound = group
                .signal
                .as_ref()
                .and_then(|disc| self.bound_disc(disc, place));
            let facts = match bound {
                Some(disc) => RouteFacts {
                    events: vec![disc],
                    ..RouteFacts::default()
                },
                None => self.facts(place, &near),
            };
            if let Some(mut crossing) = facts.own_crossing_disc(crossing_id(group.position)) {
                if let Some([start, length]) = content.crossing_place {
                    (crossing.start, crossing.length) = (start, length);
                }
                content.level_crossings.push(crossing);
            }
        }
        message.stop_if_in_shunting = match content.shunting {
            Shunting::None => false,
            Shunting::Stop => true,
            Shunting::Signal => self.facts(place, &near).own_shunting_stop().unwrap_or(false),
        };
        announce(content, ask.ahead, &mut message);
        message
    }

    /// What a point an antenna passed over tells the train, with its memory cell as it is now. `place` is where the antenna is and
    /// `ask` what a balise group is asked; see [`super::Antennas::place`].
    pub fn telegram(&self, pass: Pass, place: RoutePlace, ask: &Ask) -> Option<Telegram> {
        let placed = self.points.points().get(pass.point)?;
        let point = &placed.point;
        let cell = placed.cell.and_then(|cell| self.signs.cell(cell));
        let content = match point.system {
            AtpSystem::Shp => TelegramContent::Shp,
            AtpSystem::Etcs => {
                let variant = cell
                    .as_ref()
                    .map(|cell| cell.text.to_ascii_lowercase())
                    .unwrap_or_default();
                let mut message = self.balise_message(point, place, ask, &variant);
                message.source.clone_from(&placed.name);
                TelegramContent::Etcs(Box::new(message))
            }
        };
        Some(point.telegram(&placed.name, pass.along, cell, content))
    }
}

/// The number of the crossing of a group, by its place.
fn crossing_id(position: DVec3) -> i32 {
    let tenth = |value: f64| (value * 10.0).round() as i64;
    let place = tenth(position.x)
        .wrapping_mul(1_000_003)
        .wrapping_add(tenth(position.z));
    (place & 0x3fff_ffff) as i32 + 1
}

/// What a group announces over the track ahead, from the head of the train, which is `ahead` metres before the group.
fn announce(content: BaliseContent, ahead: f64, message: &mut EtcsMessage) {
    // false for a stretch already behind the head
    let from_head = |start: &mut f64, length: &mut f64| {
        let end = *start + *length;
        *start = (*start - ahead).max(0.0);
        *length = (end - ahead - *start).max(0.0);
        end - ahead >= 0.0
    };
    message.conditions = content.conditions;
    message
        .conditions
        .retain_mut(|condition| from_head(&mut condition.start, &mut condition.length));
    message.restrictions = content.restrictions;
    message
        .restrictions
        .retain_mut(|limit| from_head(&mut limit.start, &mut limit.length));
    let mut areas = content.mode_areas;
    areas.retain_mut(|area| from_head(&mut area.start, &mut area.length));
    message.mode_areas.append(&mut areas);
    message.revoked_restrictions = content.revoked_restrictions;
    message.level_crossings = content.level_crossings;
    (message.level_crossings)
        .retain_mut(|crossing| crossing.protected || from_head(&mut crossing.start, &mut crossing.length));
    message.text = content.text;
    message.level_transition = content.level_order.map(|order| LevelTransition {
        rbc: order.orders(EtcsLevel::Level2).then_some(order.rbc),
        level: order.level,
        at: (order.distance - ahead).max(0.0),
        acknowledge_window: order.acknowledge,
        alternatives: order.alternatives,
    });
}
