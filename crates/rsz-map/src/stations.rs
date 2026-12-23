// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/scenerystations.cpp, widgets/map.cpp (gather_stations, go_to, teleport_target)
//! The stations of a scenery, by the stop points (W4) in it.

use std::collections::{BTreeMap, HashMap};

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{EventId, MemCellId, TrackId};
use rsz_events::Events;
use rsz_scenery::timetable::{station_caption, station_key, stop_point_station};
use rsz_scenery::{Action, Command, Way};
use rsz_track::Network;

use crate::besides::{Place, Read};
use crate::index::Index;
use crate::plan::{Rect, plan, right_of};
use crate::platforms::{Platform, PlatformSource, Standing};
use crate::scan::Scan;

/// A stop so near a track is at it, metres.
const AT_TRACK: f64 = 12.0;
/// Of the eyes over the rails, metres.
const EYES: f64 = 1.8;
/// A platform so near a stop is of its station, metres.
const PLATFORM_NEAR: f64 = 60.0;
/// How far from the middle of a track somebody has to stay, metres.
const CLEAR_OF_TRACKS: f64 = 2.2;
/// How high a platform is over the rails where nothing tells it, metres.
const USUAL_HEIGHT: f64 = 0.55;

/// A stop point of a station.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    /// Where the board stands, in the world.
    pub point: DVec3,
    /// The track the memory cell names. None for a stop point of an event.
    pub track: Option<TrackId>,
    /// Where trains read it, and which way they go. None for one no track reads.
    pub place: Option<Place>,
    /// The length of the platform, metres; 0 where it isn't given.
    pub length: f64,
    /// A platform is on the left, and on the right, of a train which stops there.
    pub sides: [bool; 2],
    /// Only for trains shorter than the length (W32).
    pub short_only: bool,
}

/// Where a stop point is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Source {
    Cell(MemCellId),
    Event(EventId),
}

/// A station or a halt.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    /// Its name for the player, with the Polish letters if any stop point has them.
    pub caption: String,
    /// What two spellings of the name have in common.
    pub key: String,
    /// Its stop points, those of memory cells first.
    pub stops: Vec<Stop>,
    /// Its platforms, by their places in the list of the map.
    pub platforms: Vec<u32>,
    /// The stops with their platforms, on the plan.
    pub extent: Rect,
    /// A good place for somebody who begins on foot: beside the first stop point at worst.
    pub standing: Option<Standing>,
}

impl Station {
    /// The middle of its stops, in the world.
    pub fn middle(&self) -> DVec3 {
        self.stops.iter().map(|stop| stop.point).sum::<DVec3>() / self.stops.len().max(1) as f64
    }
}

fn has_letters(name: &str) -> bool {
    !name.is_ascii()
}

/// A station being gathered.
#[derive(Default)]
struct Found {
    name: String,
    stops: Vec<(Source, Stop)>,
}

/// The stations, in the order of their keys, and what trains read each stop by.
pub(crate) struct Stations {
    pub list: Vec<Station>,
    by_source: HashMap<Source, (u32, u32)>,
}

impl Stations {
    /// The stations of the memory cells and of the `putvalues` events with the text of a stop point.
    pub fn gather(scan: &Scan<'_>, network: &Network) -> Self {
        let mut found: BTreeMap<String, Found> = BTreeMap::new();
        let mut add = |text: &str, point: DVec3, [_, second]: [f64; 2], track, source| {
            let name = stop_point_station(text);
            if name.is_empty() || !point.is_finite() {
                return;
            }
            let entry = found.entry(station_key(name)).or_default();
            if entry.name.is_empty() || (has_letters(name) && !has_letters(&entry.name)) {
                name.clone_into(&mut entry.name);
            }
            // the last digit of the length says on which side the platform is
            let side = (second.abs() % 10.0) as u8;
            let stop = Stop {
                point,
                track,
                place: None,
                length: (second.abs() / 10.0).trunc() * 10.0,
                sides: [side & 1 != 0 && side < 4, side & 2 != 0 && side < 4],
                short_only: second < 0.0,
            };
            entry.stops.push((source, stop));
        };
        for cell in &scan.cells {
            let track = cell.cell.track.as_ref().and_then(|name| network.find(name));
            add(
                &cell.cell.text,
                cell.cell.position,
                cell.cell.values,
                track,
                Source::Cell(cell.id),
            );
        }
        for event in &scan.events {
            if let (
                Action::PutValues {
                    position,
                    command: Command::PassengerStopPoint,
                    text,
                    values,
                },
                Some(id),
            ) = (&event.event.action, event.id)
            {
                add(text, *position, *values, None, Source::Event(id));
            }
        }
        let mut stations = Self {
            list: Vec::new(),
            by_source: HashMap::new(),
        };
        for (key, found) in found {
            let station = stations.list.len() as u32;
            let mut stops = Vec::new();
            for (source, stop) in found.stops {
                stations.by_source.insert(source, (station, stops.len() as u32));
                stops.push(stop);
            }
            stations.list.push(Station {
                caption: station_caption(&found.name),
                key,
                extent: Rect::around(stops.iter().map(|stop| plan(stop.point))),
                stops,
                platforms: Vec::new(),
                standing: None,
            });
        }
        stations
    }

    /// The station and the stop of it a train reads.
    pub fn stop_of(&self, read: &Read) -> Option<(u32, u32)> {
        let source = read.cell.map_or(Source::Event(read.event), Source::Cell);
        self.by_source.get(&source).copied()
    }

    /// Tells the stops where they are read from.
    pub fn place(&mut self, reads: &[Read]) {
        for read in reads {
            let Some((station, stop)) = self.stop_of(read) else {
                continue;
            };
            if let Some(stop) = self
                .list
                .get_mut(station as usize)
                .and_then(|station| station.stops.get_mut(stop as usize))
            {
                stop.place.get_or_insert(read.place);
            }
        }
    }

    /// Joins the platforms to the stations, adds those only the stop points tell of, and looks for a place to stand.
    pub fn settle(&mut self, network: &Network, platforms: &mut Vec<Platform>) {
        let seen = Index::new(platforms.iter().map(|platform| platform.bounds));
        for station in &mut self.list {
            for stop in &station.stops {
                let near = seen.within(&Rect::about(plan(stop.point), PLATFORM_NEAR));
                let before = station.platforms.len();
                station.platforms.extend(near);
                let Some(place) = &stop.place else { continue };
                if station.platforms.len() > before || stop.length < 20.0 {
                    continue;
                }
                for (told, right) in stop.sides.into_iter().zip([false, true]) {
                    let known = |platform: &Platform| {
                        let (point, way) = place.point(network).unwrap_or_default();
                        let (way, side) = (plan(way), if right { 1.0 } else { -1.0 });
                        platform.holds(plan(point) - way * 15.0 + right_of(way) * side * 3.0)
                    };
                    if !told
                        || station
                            .platforms
                            .iter()
                            .any(|other| known(&platforms[*other as usize]))
                    {
                        continue;
                    }
                    if let Some(platform) = Platform::told(network, place, stop.length, right) {
                        station.platforms.push(platforms.len() as u32);
                        platforms.push(platform);
                    }
                }
            }
            station.platforms.sort_unstable();
            station.platforms.dedup();
            let own = station
                .platforms
                .iter()
                .map(|platform| platforms[*platform as usize].bounds);
            station.extent = own.fold(station.extent, Rect::union);
            // beside the board, if there is no better place
            station.standing = stand(network, station, platforms).or_else(|| {
                let stop = station.stops.first()?;
                let feet = stop.point;
                let rail = nearest_place(network, feet)
                    .and_then(|place| place.point(network))
                    .map(|(rail, _)| DVec3::new(rail.x, feet.y, rail.z));
                let facing = rail.map_or(DVec3::Z, |rail| (rail - feet).normalize_or(DVec3::Z));
                Some(Standing {
                    feet,
                    facing,
                    sure: false,
                })
            });
        }
    }
}

/// The best place to stand at a station: on a platform which is there, near the front of where a train stops.
fn stand(network: &Network, station: &Station, platforms: &[Platform]) -> Option<Standing> {
    let mut guess = None;
    for stop in &station.stops {
        let Some(place) = stop.place.or_else(|| nearest_place(network, stop.point)) else {
            continue;
        };
        let back = Place {
            forwards: !place.forwards,
            ..place
        };
        let route = network.route_ahead(back.route(), 80.0);
        // the board stands on the platform as a rule
        let Some((at, way)) = place.point(network) else {
            continue;
        };
        let board = (plan(stop.point) - plan(at)).dot(right_of(plan(way)));
        let sides = match stop.sides {
            [true, false] => [-1.0, 1.0],
            [false, true] => [1.0, -1.0],
            _ if board < 0.0 => [-1.0, 1.0],
            _ => [1.0, -1.0],
        };
        for behind in [25.0, 15.0, 35.0, 45.0, 10.0, 55.0, 65.0, 5.0, 75.0] {
            let Some((rail, before)) =
                (network.route_point(&route, behind)).zip(network.route_point(&route, behind - 1.0))
            else {
                continue;
            };
            let way = (plan(before) - plan(rail)).normalize_or_zero();
            for side in sides {
                for out in [3.4, 4.2, 5.0, 2.9, 6.5] {
                    let feet = plan(rail) + right_of(way) * side * out;
                    let on = station
                        .platforms
                        .iter()
                        .map(|platform| &platforms[*platform as usize])
                        .find(|platform| {
                            platform.source == PlatformSource::Seen
                            && platform.holds(feet)
                            // nobody is put onto a footbridge
                            && platform.height.is_some_and(|height| (-0.3..1.6).contains(&(height - rail.y)))
                        });
                    if !is_clear(network, feet, rail.y) {
                        continue;
                    }
                    let height = on
                        .and_then(|platform| platform.height)
                        .unwrap_or(rail.y + USUAL_HEIGHT);
                    let standing = Standing {
                        feet: crate::plan::world(feet, height),
                        facing: (DVec3::new(rail.x, height, rail.z) - crate::plan::world(feet, height))
                            .normalize_or(DVec3::Z),
                        sure: on.is_some(),
                    };
                    if standing.sure {
                        return Some(standing);
                    }
                    guess.get_or_insert(standing);
                }
            }
        }
    }
    guess
}

/// Whether no track is so near that a train would strike somebody there.
fn is_clear(network: &Network, feet: DVec2, height: f64) -> bool {
    let feet = crate::plan::world(feet, height);
    let rail = |track: &rsz_track::Track| track.way == Way::Rail;
    // a track on another level doesn't count
    network.nearest(feet, CLEAR_OF_TRACKS, rail).is_none()
}

/// The place on the rails nearest to a stop no track reads. Which way trains go there isn't known.
fn nearest_place(network: &Network, point: DVec3) -> Option<Place> {
    let spot = network.nearest(point, AT_TRACK, |track| track.way == Way::Rail)?;
    Some(Place {
        track: spot.track,
        path: spot.path,
        distance: spot.distance,
        forwards: true,
    })
}

/// Where a camera goes for a point of the plan: over the track nearest to it, as high as the eyes of a person over the rails, or
/// at `height` where no track is near.
pub fn eyes_over(network: &Network, point: DVec2, height: f64) -> DVec3 {
    // the original looks in the cells around the point, 250 m wide each
    const NEAR: f64 = 250.0;
    let mut best: Option<(f64, f64)> = None;
    for track in network.near(crate::plan::world(point, height), NEAR) {
        for path in network.track(track).into_iter().flat_map(|track| &track.paths) {
            // the height of the point isn't known, so the nearest one is that on the plan
            let mut from = path.end(0);
            let steps = path.intervals().min(1000);
            for step in 1..=steps {
                let to = path.point(step as f64 / steps as f64);
                let (a, b) = (plan(from), plan(to));
                let on = crate::lines::nearest_on(a, b, point);
                let away = on.distance(point);
                if away <= NEAR && best.is_none_or(|(known, _)| away < known) {
                    let share = if a == b {
                        0.0
                    } else {
                        on.distance(a) / b.distance(a)
                    };
                    best = Some((away, from.y + (to.y - from.y) * share));
                }
                from = to;
            }
        }
    }
    crate::plan::world(point, best.map_or(height, |(_, rail)| rail + EYES))
}

/// Finds the stations whose name has the text in it, in any spelling: those which begin with it first.
pub(crate) fn search(stations: &[Station], text: &str) -> Vec<usize> {
    let key = station_key(text.trim());
    let place = |station: &Station| station.key.find(&key);
    let mut found: Vec<usize> = (0..stations.len())
        .filter(|index| place(&stations[*index]).is_some())
        .collect();
    if !key.is_empty() {
        found.sort_by_key(|index| {
            let station = &stations[*index];
            // the start of a word is better than the middle of one
            let rank = match place(station) {
                _ if station.key == key => 0,
                Some(0) => 1,
                Some(at) if station.key.as_bytes().get(at - 1) == Some(&b'_') => 2,
                _ => 3,
            };
            (rank, *index)
        });
    }
    found
}

/// The commands of limits a sign beside the track gives.
pub(crate) fn is_limit(read: &Read, events: &Events) -> bool {
    matches!(read.command.as_str(), "RoadVelocity" | "SectionVelocity")
        && events.sign(read.event).is_some_and(|sign| sign.cell.is_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{LINE, World, track};

    fn stations(text: &str) -> Vec<Station> {
        let world = World::read(text);
        Stations::gather(&Scan::new(&world.entries, world.events.program()), &world.network).list
    }

    #[test]
    fn stations_are_gathered_from_cells_and_events_whatever_the_spelling() {
        let found = stations(
            "event a putvalues 0 none 5 0 0 PassengerStopPoint:Dolna 0 0 endevent
             event b putvalues 0 none 1 0 0 PassengerStopPoint:Biala_Podlaska#W4-1 0 233 endevent
             event c putvalues 0 none 2 0 0 SetVelocity 0 0 endevent
             node -1 0 cell memcell 3 0 0 PassengerStopPoint:BIAŁA_PODLASKA#2 -5.4 -321 t memcell_end
             node -1 0 cell memcell 3 0 0 PassengerStopPoint:Biała_Podlaska#2 -5.4 -321 none endmemcell
             node -1 0 empty memcell 3 0 0 PassengerStopPoint:#2 0 0 none endmemcell
             event d getvalues 0 cell endevent",
        );
        let names: Vec<_> = found
            .iter()
            .map(|station| (station.caption.as_str(), station.key.as_str()))
            .collect();
        assert_eq!(names, [("BIAŁA PODLASKA", "biala_podlaska"), ("Dolna", "dolna")]);
        // the cells come before the events
        let stops: Vec<_> = found[0]
            .stops
            .iter()
            .map(|stop| (stop.point.x, stop.length, stop.sides, stop.short_only))
            .collect();
        let cell = (3.0, 320.0, [true, false], true);
        assert_eq!(stops, [cell, cell, (1.0, 230.0, [true, true], false)]);
        assert_eq!(found[1].stops[0].sides, [false, false]);
    }

    #[test]
    fn a_station_has_its_stops_on_the_tracks_a_platform_and_a_place_to_stand() {
        let world = World::read(LINE);
        let map = world.map();
        let [station] = map.stations() else {
            panic!("one station")
        };
        assert_eq!(station.caption, "Górna Łąka");
        let place = station.stops[0].place.unwrap();
        assert_eq!(
            (world.name(place.track), place.forwards, place.distance.round()),
            ("t2", true, 80.0)
        );
        assert_eq!(station.platforms.len(), 1);
        assert!(station.extent.size().y > 95.0);
        let standing = station.standing.unwrap();
        // on the right of a train to +z, 25 m behind the board, looking at the track
        assert!(
            (standing.feet - DVec3::new(-3.4, 0.18 + 0.55, 155.0)).length() < 0.3,
            "{standing:?}"
        );
        assert!(standing.facing.x > 0.99 && !standing.sure);
        assert!((standing.yaw() - std::f64::consts::FRAC_PI_2).abs() < 0.01);
    }

    #[test]
    fn nobody_stands_on_the_next_track() {
        let text = LINE.to_owned() + &track("beside", [-4.0, 0.0], [-4.0, 300.0], "");
        let world = World::read(&text);
        let standing = world.map().stations()[0].standing.unwrap();
        assert!(standing.feet.x > 3.0 || standing.feet.x < -6.0, "{standing:?}");
    }

    #[test]
    fn a_name_is_found_by_a_part_of_it() {
        let stop = |name: &str| {
            format!("event {name} putvalues 0 none 1 0 0 PassengerStopPoint:{name} 0 0 endevent ")
        };
        let all = stations(
            &["Zamość", "Nowy_Zamość", "Podzamcze", "Łódź_Kaliska"]
                .map(stop)
                .concat(),
        );
        let find = |text: &str| {
            search(&all, text)
                .into_iter()
                .map(|at| all[at].caption.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(find("ZAMO"), ["Zamość", "Nowy Zamość"]);
        assert_eq!(find("zam"), ["Zamość", "Nowy Zamość", "Podzamcze"]);
        assert_eq!(find("lodz kal"), ["Łódź Kaliska"]);
        assert_eq!(find("").len(), 4);
        assert!(find("x").is_empty());
    }

    #[test]
    fn the_eyes_are_over_the_nearest_track() {
        let world = World::read(LINE);
        let eyes = eyes_over(&world.network, DVec2::new(30.0, 250.0), 77.0);
        assert!(
            (eyes - DVec3::new(-30.0, 1.0 + 0.18 + 1.8, 250.0)).length() < 0.02,
            "{eyes}"
        );
        assert_eq!(eyes_over(&world.network, DVec2::new(3000.0, 250.0), 77.0).y, 77.0);
    }
}
