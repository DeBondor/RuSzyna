// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map_objects.cpp (find_in_range), widgets/map.cpp
//! What is under a point of the map, and what can be ordered there.

use rsz_core::VehicleId;
use rsz_core::glam::DVec2;
use rsz_track::MapPath;

use crate::map::{Live, Map, picked};
use crate::orders::{self, Order};
use crate::plan::{Rect, plan};
use crate::switches::ControlKind;
use crate::text::Label;

/// Something of the map. The numbers are places in the lists of the [`Map`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Thing {
    Vehicle(VehicleId),
    Signal(usize),
    Switch(usize),
    CrossSwitch(usize),
    Control(usize),
    Post(usize),
    Station(usize),
    Track(MapPath),
    /// By its number.
    Obstacle(u32),
}

/// Something under a point.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// What it is.
    pub thing: Thing,
    /// Where it is on the plan.
    pub at: DVec2,
    /// How far from the point asked for, metres.
    pub away: f64,
    /// What it is called.
    pub title: Label,
    /// How it is now.
    pub details: Vec<Label>,
    /// What can be ordered. Those the player may not order are there too, see [`Order::is_allowed`].
    pub orders: Vec<Order>,
}

/// A label with a name in it.
fn named(key: &'static str, name: Option<&str>) -> Label {
    Label::new(key).with("name", name.unwrap_or("?"))
}

impl Map {
    /// What there is within a distance of a point of the plan, metres: the things one can point at by how far they are, then the
    /// station and the nearest track. The original looks as far as 0.03 of half of its window, which is about 10 pixels.
    pub fn under(&self, point: DVec2, reach: f64, live: &Live<'_>) -> Vec<Found> {
        let rect = Rect::about(point, reach);
        let mut found = Vec::new();
        let mut add = |thing, at: DVec2, title, details, orders: Vec<Order>| {
            let away = at.distance(point);
            if away < reach {
                found.push(Found {
                    thing,
                    at,
                    away,
                    title,
                    details,
                    orders,
                });
            }
        };
        for vehicle in live.vehicles {
            let Some(label) = &vehicle.label else { continue };
            let title = if vehicle.speed.abs() > 0.1 {
                named("map.vehicle.moving", Some(label)).with("speed", (vehicle.speed.abs() * 3.6).round())
            } else {
                named("map.vehicle", Some(label))
            };
            add(
                Thing::Vehicle(vehicle.id),
                plan(vehicle.position),
                title,
                Vec::new(),
                Vec::new(),
            );
        }
        for (at, signal) in picked(&self.signals, &self.indices.signals, &rect) {
            let title = named("map.signal", Some(&signal.name));
            let mut details = vec![live.aspect(signal).label()];
            let mut orders = orders::of_signal(signal, live);
            let mut routes = live.dispatched().routes.iter();
            if let Some(route) = routes.find(|route| route.from == signal.cell) {
                let (words, order) = self.of_route(route, live);
                details.extend(words);
                orders.extend(order);
            }
            add(Thing::Signal(at), plan(signal.position), title, details, orders);
        }
        for (at, switch) in picked(&self.switches, &self.indices.switches, &rect) {
            let title = named("map.switch", switch.name.as_deref());
            let details = vec![live.switch(switch.track).label()];
            add(
                Thing::Switch(at),
                plan(switch.points),
                title,
                details,
                orders::of_switch(switch, live),
            );
        }
        for (at, cross) in picked(&self.crosses, &self.indices.crosses, &rect) {
            let title = named("map.cross_switch", Some(&cross.name));
            add(
                Thing::CrossSwitch(at),
                plan(cross.position),
                title,
                Vec::new(),
                orders::of_cross(cross, live),
            );
        }
        for (at, control) in picked(&self.controls, &self.indices.controls, &rect) {
            let key = match control.kind {
                ControlKind::Switch => "map.switch",
                ControlKind::Crossing => "map.crossing",
                ControlKind::Single => "map.control",
            };
            let title = named(key, Some(&control.name));
            add(
                Thing::Control(at),
                plan(control.position),
                title,
                Vec::new(),
                orders::of_control(control, live),
            );
        }
        for (at, (post, _)) in picked(&self.posts, &self.indices.posts, &rect) {
            let title = named("map.post", Some(&post.kilometre.to_string()));
            add(
                Thing::Post(at),
                plan(post.position),
                title,
                Vec::new(),
                Vec::new(),
            );
        }
        for obstacle in &live.dispatched().obstacles {
            let hit = obstacle.hit.then(|| Label::new("map.obstacle.hit"));
            add(
                Thing::Obstacle(obstacle.number),
                plan(obstacle.position),
                named("map.obstacle", Some(&obstacle.name)),
                hit.into_iter().collect(),
                Vec::new(),
            );
        }
        found.sort_by(|a, b| a.away.total_cmp(&b.away));
        for (at, station) in picked(&self.stations, &self.indices.stations, &rect) {
            found.push(Found {
                thing: Thing::Station(at),
                at: plan(station.middle()),
                away: plan(station.middle()).distance(point),
                title: named("map.station", Some(&station.caption)),
                details: Vec::new(),
                orders: Vec::new(),
            });
        }
        if let Some((path, away)) = self.paths_near(point, reach).first() {
            found.push(self.track_under(*path, point, *away, live));
        }
        found
    }

    fn track_under(&self, path: MapPath, point: DVec2, away: f64, live: &Live<'_>) -> Found {
        let track = live.network.track(path.track);
        let name = track
            .and_then(|track| track.name.as_deref())
            .filter(|name| *name != "none");
        let title = match name {
            Some(name) => named("map.track", Some(name)),
            None => Label::new("map.unnamed"),
        };
        let occupied = if live.is_occupied(path.track) {
            "map.track.occupied"
        } else {
            "map.track.free"
        };
        let mut details = vec![Label::new(occupied)];
        let velocity = live.velocity(path.track);
        if live.is_shut(path.track) {
            details.push(Label::new("map.track.shut"));
        } else if velocity > 0.0 {
            details.push(Label::new("map.track.limit").with("speed", velocity));
        }
        let mut orders = Vec::new();
        for route in &live.dispatched().routes {
            if route.is_over(path.track) {
                let (words, order) = self.of_route(route, live);
                details.extend(words);
                orders.extend(order);
            }
        }
        Found {
            thing: Thing::Track(path),
            at: point,
            away,
            title,
            details,
            orders,
        }
    }

    /// The paths an order of a slip switch would set, to be shown while the mouse is on its button.
    pub fn preview(&self, cross: usize, way: usize) -> Vec<MapPath> {
        let Some((cross, way)) = self
            .crosses
            .get(cross)
            .and_then(|cross| Some((cross, cross.ways.get(way)?)))
        else {
            return Vec::new();
        };
        let path = |at: usize| MapPath {
            track: cross.tracks[at],
            path: way.sets[at].unwrap_or(0),
        };
        way.goes_over().map(path).collect()
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::DVec3;

    use super::*;
    use crate::map::VehicleMark;
    use crate::testing::{LINE, World, switch};
    use crate::text::Language;

    fn mark(id: u32, z: f64, label: Option<&str>) -> VehicleMark {
        VehicleMark {
            id: VehicleId(id),
            position: DVec3::new(0.0, 0.0, z),
            front: DVec3::Z,
            length: 15.0,
            label: label.map(str::to_owned),
            speed: -10.0,
        }
    }

    #[test]
    fn what_is_near_comes_by_its_distance_and_then_the_track() {
        let text = LINE.to_owned()
            + &switch("zw7", 0.0, 300.0)
            + "node -1 0 none eventlauncher 1 0 303 100 4 0 a_s5 none end
               node -1 0 none model -3 0 100 0 testowo/km_05.t3d none endmodel";
        let world = World::read(&text);
        let map = world.map();
        let vehicles = [mark(1, 118.0, Some("os101")), mark(2, 121.0, None)];
        let live = world.live(&vehicles);
        let things = |z: f64, reach| -> Vec<Thing> {
            map.under(DVec2::new(0.0, z), reach, &live)
                .into_iter()
                .map(|found| found.thing)
                .collect()
        };
        let track = |name| {
            Thing::Track(MapPath {
                track: world.track(name),
                path: 0,
            })
        };
        assert_eq!(
            things(119.0, 5.0),
            [
                Thing::Vehicle(VehicleId(1)),
                Thing::Signal(0),
                Thing::Station(0),
                track("t2")
            ]
        );
        assert_eq!(
            things(301.0, 5.0),
            [Thing::Switch(0), Thing::Control(0), track("zw7")]
        );
        assert_eq!(things(100.0, 4.0)[0], Thing::Post(0));
        assert!(map.under(DVec2::new(500.0, 0.0), 5.0, &live).is_empty());

        let found = map.under(DVec2::new(0.0, 119.0), 5.0, &live);
        let texts: Vec<_> = found
            .iter()
            .map(|found| found.title.render(Language::English))
            .collect();
        assert_eq!(
            texts,
            ["Train os101, 36 km/h", "Signal a", "Górna Łąka", "Track t2"]
        );
        assert_eq!(found[1].details[0].render(Language::Polish), "Stój");
        assert_eq!(found[1].orders.len(), 1);
        let details: Vec<_> = found[3]
            .details
            .iter()
            .map(|label| label.render(Language::English))
            .collect();
        assert_eq!(details, ["free", "up to 100 km/h"]);
    }

    #[test]
    fn a_preview_shows_the_two_switches_of_a_way() {
        let mut text = String::new();
        for (index, letter) in ["a", "b", "c", "d"].into_iter().enumerate() {
            text += &switch(&format!("x{letter}"), 0.0, index as f64 * 40.0);
            text += &format!(
                "event x{letter}0 switch 0 x{letter} 0 endevent event x{letter}1 switch 0 x{letter} 1 endevent "
            );
        }
        // names of two letters are too short for the original
        text = text.replace(" x", " rx");
        for (way, one, other) in [
            ("ac", "a1", "c0"),
            ("ad", "a0", "d0"),
            ("bc", "b0", "c1"),
            ("bd", "b1", "d1"),
        ] {
            text += &format!("event rx:{way} multiple 0 none rx{one} rx{other} endevent ");
        }
        let world = World::read(&text);
        let map = world.map();
        let path = |name: &str, path| MapPath {
            track: world.track(name),
            path,
        };
        assert_eq!(map.preview(0, 0), [path("rxa", 1), path("rxc", 0)]);
        assert!(map.preview(0, 9).is_empty() && map.preview(1, 0).is_empty());
        let found = map.under(plan(map.cross_switches()[0].position), 3.0, &world.live(&[]));
        assert_eq!(
            (found[0].thing, found[0].orders.len()),
            (Thing::CrossSwitch(0), 4)
        );
        // everything stands on 0 as it was loaded
        assert_eq!(
            found[0]
                .orders
                .iter()
                .map(|order| order.holds)
                .collect::<Vec<_>>(),
            [false, true, false, false]
        );
    }
}
