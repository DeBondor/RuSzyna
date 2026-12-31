// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (render_map_lines, render_labels), world/Track.cpp (get_map_active_paths, get_map_future_paths)
//! The map as shapes. The nearer one looks, the more there is.

use rsz_core::glam::{DVec2, Vec2};
use rsz_track::{MapMarks, MapPath, Network};

use crate::besides::Place;
use crate::dispatch::{RouteLook, RoutePart, place_of};
use crate::lines::joined;
use crate::map::{HIGHLIGHT_DISTANCE, Live, Map, VehicleMark, picked};
use crate::plan::{Rect, View, plan};
use crate::shapes::{Align, Role, Shape, Sheet};
use crate::signals::{Aspect, Signal};
use crate::switches::{ControlKind, SwitchState};
use crate::text::{Label, Language};

/// The widths of the lines, pixels.
pub(crate) const TRACK_WIDTH: f32 = 1.2;
pub(crate) const SET_WIDTH: f32 = 2.4;
pub(crate) const OCCUPIED_WIDTH: f32 = 5.0;
pub(crate) const WIRE_WIDTH: f32 = 0.8;
pub(crate) const AHEAD_DASH: [f32; 2] = [9.0, 4.0];
pub(crate) const DEAD_DASH: [f32; 2] = [2.0, 5.0];

/// The coarsest scales things are drawn at, metres in a pixel.
mod until {
    pub const SWITCH: f64 = 2.5;
    pub const SWITCH_NAME: f64 = 0.35;
    pub const SIGNAL: f64 = 3.0;
    pub const SIGNAL_NAME: f64 = 0.45;
    pub const CONTROL: f64 = 1.2;
    pub const WIRE: f64 = 1.0;
    pub const ROAD: f64 = 20.0;
    pub const PLATFORM: f64 = 6.0;
    pub const VEHICLE: f64 = 1.5;
    pub const KILOMETRE: f64 = 25.0;
    pub const HECTOMETRE: f64 = 0.8;
    pub const OBSTACLE: f64 = 25.0;
    pub const OBSTACLE_NAME: f64 = 1.2;
}

/// What to draw, and how large.
#[derive(Clone, Debug)]
pub struct DrawOptions<'a> {
    /// How large texts and signs are: 1 for a usual screen.
    pub size: f32,
    /// The language of the few words there are.
    pub language: Language,
    /// The overhead wire.
    pub wires: bool,
    /// Roads and waters.
    pub surroundings: bool,
    /// The kilometre posts.
    pub posts: bool,
    /// The controls: level crossings and the like.
    pub controls: bool,
    /// The names of the stations, the switches and the signals.
    pub names: bool,
    /// Paths to be shown on top, for what the mouse is on, see [`Map::preview`].
    pub highlighted: &'a [MapPath],
}

impl Default for DrawOptions<'_> {
    fn default() -> Self {
        Self {
            size: 1.0,
            language: Language::English,
            wires: true,
            surroundings: true,
            posts: true,
            controls: true,
            names: true,
            highlighted: &[],
        }
    }
}

/// The way of a place on the picture, a unit vector.
fn way_of(place: &Place, network: &Network, view: &View) -> Option<(Vec2, Vec2)> {
    let (point, way) = place.point(network)?;
    let at = view.pixel(plan(point));
    let ahead = view.pixel(plan(point + way * view.scale.max(1.0))) - at;
    Some((at.as_vec2(), ahead.as_vec2().normalize_or(Vec2::NEG_Y)))
}

/// The corners of a rectangle about a point, along a way.
fn block(at: Vec2, way: Vec2, long: f32, wide: f32) -> [Vec2; 4] {
    let (along, across) = (way * long * 0.5, Vec2::new(-way.y, way.x) * wide * 0.5);
    [
        at - along - across,
        at + along - across,
        at + along + across,
        at - along + across,
    ]
}

/// The places for a text around a point.
fn around(at: Vec2, off: f32) -> [(Vec2, Align); 4] {
    [
        (at + Vec2::new(off, 0.0), Align::Left),
        (at - Vec2::new(off, 0.0), Align::Right),
        (at - Vec2::new(0.0, off + 5.0), Align::Middle),
        (at + Vec2::new(0.0, off + 5.0), Align::Middle),
    ]
}

impl Live<'_> {
    /// Which tracks are taken and which lie around the trains. It goes through all tracks, so once for a picture is enough, and
    /// now and then will do.
    pub fn marks(&self) -> MapMarks {
        self.network.map_marks(HIGHLIGHT_DISTANCE)
    }
}

impl Map {
    /// The map in a window onto the plan, with [`Live::marks`] of the same moment.
    pub fn draw(
        &self,
        view: &View,
        live: &Live<'_>,
        marks: &MapMarks,
        options: &DrawOptions<'_>,
    ) -> Vec<Shape> {
        let mut sheet = Sheet::new(view.size);
        let picture = Picture {
            map: self,
            view,
            live,
            options,
            // a little more, for signs which reach into the picture
            seen: view.seen().grown(20.0 * view.scale),
            scale: view.scale * f64::from(options.size.max(0.1)),
        };
        picture.ground(&mut sheet);
        picture.tracks(&mut sheet, marks);
        picture.vehicles(&mut sheet);
        picture.signals(&mut sheet);
        picture.obstacles(&mut sheet);
        picture.names(&mut sheet);
        sheet.shapes
    }
}

struct Picture<'a> {
    map: &'a Map,
    view: &'a View,
    live: &'a Live<'a>,
    options: &'a DrawOptions<'a>,
    seen: Rect,
    /// Metres in a pixel of a usual screen.
    scale: f64,
}

impl Picture<'_> {
    fn ground(&self, sheet: &mut Sheet) {
        let size = self.options.size;
        if self.options.surroundings && self.scale <= until::ROAD {
            let wide = |metres: f64| ((metres / self.view.scale) as f32).clamp(1.0, 40.0);
            for (lines, role, width) in [
                (&self.map.waters, Role::Water, wide(12.0)),
                (&self.map.roads, Role::Road, wide(6.0)),
            ] {
                for line in lines.within(&self.seen, self.view.scale) {
                    sheet.plan_line(self.view, line, role, width, None);
                }
            }
        }
        if self.scale <= until::PLATFORM {
            for (_, platform) in picked(&self.map.platforms, &self.map.indices.platforms, &self.seen) {
                for corners in &platform.triangles {
                    let corners = corners.map(|corner| self.view.pixel(corner).as_vec2());
                    // a little larger, or the seams between them shine through
                    let middle = corners.iter().sum::<Vec2>() / 3.0;
                    let grown = |corner: Vec2| corner + (corner - middle).normalize_or_zero() * 0.7;
                    sheet.area(corners.map(grown), Role::Platform);
                }
            }
        }
        if self.options.wires && self.scale <= until::WIRE {
            for (source, lines) in &self.map.wires {
                let (role, dash) = match self.live.has_power(*source) {
                    true => (Role::Wire, None),
                    false => (Role::DeadWire, Some(DEAD_DASH.map(|part| part * size))),
                };
                for line in lines.within(&self.seen, self.view.scale) {
                    sheet.plan_line(self.view, line, role, WIRE_WIDTH * size, dash);
                }
            }
        }
    }

    fn paths(&self, sheet: &mut Sheet, paths: &[MapPath], role: Role, width: f32, dash: Option<[f32; 2]>) {
        let lines = paths.iter().filter_map(|path| self.map.line(*path));
        let seen = lines.filter(|line| Rect::around(line.iter().copied()).meets(&self.seen));
        let cell = |point: DVec2| (point * 10.0).round().to_array().map(|part| part as i64);
        for line in joined(seen.map(<[_]>::to_vec).collect(), cell) {
            let dash = dash.map(|dash| dash.map(|part| part * self.options.size));
            sheet.plan_line(self.view, &line, role, width * self.options.size, dash);
        }
    }

    fn tracks(&self, sheet: &mut Sheet, marks: &MapMarks) {
        for line in self.map.rails.within(&self.seen, self.view.scale) {
            sheet.plan_line(
                self.view,
                line,
                Role::Track,
                TRACK_WIDTH * self.options.size,
                None,
            );
        }
        let dispatched = self.live.dispatched();
        // under all others, so that what is on a route is seen in its tube
        for route in &dispatched.routes {
            self.route(sheet, &route.parts, RouteLook::of(route));
        }
        // in the order of the original: what lies around the trains, the switches, the taken tracks, what is pointed at
        self.paths(sheet, &marks.around, Role::Ahead, SET_WIDTH, Some(AHEAD_DASH));
        if self.scale <= until::SWITCH {
            self.paths(sheet, &marks.set, Role::Set, SET_WIDTH, None);
        }
        self.paths(sheet, &marks.occupied, Role::Occupied, OCCUPIED_WIDTH, None);
        self.paths(
            sheet,
            self.options.highlighted,
            Role::Highlight,
            OCCUPIED_WIDTH,
            None,
        );
        if let Some(proposed) = &dispatched.proposed {
            let look = RouteLook::Proposed {
                allowed: proposed.allowed,
            };
            self.route(sheet, &proposed.parts, look);
        }
    }

    fn route(&self, sheet: &mut Sheet, parts: &[RoutePart], look: RouteLook) {
        for line in self.map.route_lines(self.live.network, parts) {
            let pixels = line.iter().map(|point| Vec2::from(self.view.to_picture(*point)));
            sheet.route(&pixels.collect::<Vec<_>>(), look, self.options.size);
        }
    }

    fn obstacles(&self, sheet: &mut Sheet) {
        if self.scale > until::OBSTACLE {
            return;
        }
        let size = 8.0 * self.options.size;
        for obstacle in &self.live.dispatched().obstacles {
            let at = place_of(obstacle);
            if self.seen.holds(at) {
                let at = self.view.pixel(at).as_vec2();
                sheet.obstacle(at, obstacle.hit, size);
                sheet.keep_clear(at, size);
            }
        }
    }

    fn vehicles(&self, sheet: &mut Sheet) {
        for vehicle in self.live.vehicles {
            let at = plan(vehicle.position);
            if !self.seen.grown(vehicle.length).holds(at) {
                continue;
            }
            let ahead = self.view.pixel(at + plan(vehicle.front)) - self.view.pixel(at);
            let way = ahead.as_vec2().normalize_or(Vec2::NEG_Y);
            let at = self.view.pixel(at).as_vec2();
            if self.scale <= until::VEHICLE {
                let long = (((vehicle.length - 1.0) / self.view.scale) as f32).max(3.0);
                let wide = ((3.0 / self.view.scale) as f32).max(3.0 * self.options.size);
                sheet.area(block(at, way, long, wide), Role::Vehicle);
            }
            if vehicle.label.is_some() {
                self.train(sheet, vehicle, at, way);
            }
        }
    }

    /// The sign of a train: an arrow the way it goes, a disc for one which stands.
    fn train(&self, sheet: &mut Sheet, vehicle: &VehicleMark, at: Vec2, way: Vec2) {
        let size = 6.0 * self.options.size;
        if vehicle.speed.abs() > 0.1 {
            let way = way * vehicle.speed.signum() as f32;
            let across = Vec2::new(-way.y, way.x);
            let corners = [
                at + way * 1.3 * size,
                at - way * size + across * size,
                at - way * size - across * size,
            ];
            sheet.mark(&corners, Role::Vehicle);
        } else {
            let corner = |step: f32| Vec2::from_angle(step * std::f32::consts::FRAC_PI_4) * size;
            sheet.mark(
                &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0].map(|step| at + corner(step)),
                Role::Vehicle,
            );
        }
        sheet.keep_clear(at, size);
    }

    /// Where the sign of a signal is, on the side of the track it stands on, and the way it is for.
    fn signal_sign(&self, signal: &Signal, size: f32) -> (Vec2, Vec2) {
        let Some((rail, way)) = signal
            .place()
            .and_then(|place| way_of(place, self.live.network, self.view))
        else {
            return (self.view.pixel(plan(signal.position)).as_vec2(), Vec2::NEG_Y);
        };
        // so far from the track that two of the two ways don't meet, however small the picture is
        let stands = self.view.pixel(plan(signal.position)).as_vec2() - rail;
        let right = Vec2::new(-way.y, way.x);
        let aside = stands.dot(right);
        let side = if aside < -0.1 { -1.0 } else { 1.0 };
        (rail + right * side * aside.abs().max(size * 1.1), way)
    }

    fn signals(&self, sheet: &mut Sheet) {
        if self.scale > until::SIGNAL {
            return;
        }
        let near = ((until::SIGNAL / self.scale).log2() as f32).clamp(0.0, 4.0);
        for (_, signal) in picked(&self.map.signals, &self.map.indices.signals, &self.seen) {
            let aspect = self.live.aspect(signal);
            // those for shunting are many, and only for who looks closely
            if aspect.is_for_shunting() && self.scale > 0.4 * until::SIGNAL {
                continue;
            }
            let size = (4.0 + near) * self.options.size;
            let (at, way) = self.signal_sign(signal, size);
            sheet.signal(at, way, aspect, size);
            sheet.keep_clear(at, size);
        }
    }

    /// The texts, the most important ones first, since a later one gives way.
    fn names(&self, sheet: &mut Sheet) {
        let size = self.options.size;
        let pixel = |point| self.view.pixel(plan(point)).as_vec2();
        for vehicle in self.live.vehicles {
            if let Some(label) = &vehicle.label
                && self.seen.holds(plan(vehicle.position))
            {
                sheet.label(
                    label,
                    &around(pixel(vehicle.position), 10.0 * size),
                    13.0 * size,
                    Role::Ink,
                );
            }
        }
        if self.options.names {
            self.station_names(sheet);
        }
        if self.options.names && self.scale <= until::OBSTACLE_NAME {
            for obstacle in &self.live.dispatched().obstacles {
                if self.seen.holds(place_of(obstacle)) {
                    let places = around(pixel(obstacle.position), 12.0 * size);
                    sheet.label(&obstacle.name, &places, 11.0 * size, Role::Ink);
                }
            }
        }
        if self.options.names && self.scale <= until::SIGNAL_NAME {
            for (_, signal) in picked(&self.map.signals, &self.map.indices.signals, &self.seen) {
                let (at, _) = self.signal_sign(signal, 8.0 * size);
                let text = match self.live.aspect(signal) {
                    Aspect::Go {
                        speed: Some(speed), ..
                    } => format!("{} {speed}", signal.name),
                    _ => signal.name.to_string(),
                };
                sheet.label(&text, &around(at, 11.0 * size), 10.0 * size, Role::FaintInk);
            }
        }
        if self.scale <= until::SWITCH_NAME {
            for (_, switch) in picked(&self.map.switches, &self.map.indices.switches, &self.seen) {
                let state = self.live.switch(switch.track);
                let sign = match state {
                    SwitchState {
                        run_through: true, ..
                    } => "!",
                    SwitchState { moving: true, .. } => "~",
                    SwitchState { set: 0, .. } => "+",
                    _ => "-",
                };
                let role = if state.run_through {
                    Role::Warning
                } else {
                    Role::FaintInk
                };
                let name = switch
                    .name
                    .as_deref()
                    .filter(|name| self.options.names && *name != "none")
                    .unwrap_or_default();
                let text = format!("{name} {sign}");
                sheet.label(
                    text.trim(),
                    &around(pixel(switch.points), 8.0 * size),
                    10.0 * size,
                    role,
                );
            }
        }
        if self.options.controls && self.scale <= until::CONTROL {
            for (_, control) in picked(&self.map.controls, &self.map.indices.controls, &self.seen) {
                // those of switches are drawn as the switches they throw
                if control.kind == ControlKind::Crossing {
                    let at = pixel(control.position);
                    for way in [Vec2::new(1.0, 1.0), Vec2::new(1.0, -1.0)] {
                        sheet.line(
                            [at - way * 5.0 * size, at + way * 5.0 * size],
                            Role::Warning,
                            2.0 * size,
                            None,
                        );
                    }
                }
            }
        }
        if self.options.posts && self.scale <= until::KILOMETRE {
            for (_, (post, _)) in picked(&self.map.posts, &self.map.indices.posts, &self.seen) {
                if post.kilometre.0 % 10 == 0 || self.scale <= until::HECTOMETRE {
                    let at = pixel(post.position);
                    if sheet.label(
                        &post.kilometre.to_string(),
                        &around(at, 7.0 * size),
                        9.0 * size,
                        Role::FaintInk,
                    ) {
                        sheet.area(block(at, Vec2::X, 4.0 * size, 4.0 * size), Role::FaintInk);
                    }
                }
            }
        }
    }

    fn station_names(&self, sheet: &mut Sheet) {
        let size = self.options.size;
        let mut stations: Vec<_> = picked(&self.map.stations, &self.map.indices.stations, &self.seen)
            .map(|(_, station)| station)
            .collect();
        // from afar the largest ones have their names
        stations.sort_by_key(|station| std::cmp::Reverse(station.stops.len()));
        for station in stations {
            let at = self.view.pixel(plan(station.middle())).as_vec2();
            let off = match self.scale <= until::PLATFORM {
                // beside the tracks of it
                true => ((station.extent.size().min_element() * 0.5 / self.view.scale) as f32)
                    .clamp(14.0 * size, 60.0 * size),
                false => 8.0 * size,
            };
            let text = Label::new("map.station")
                .with("name", &station.caption)
                .render(self.options.language);
            let drawn = sheet.label(&text, &around(at, off), 14.0 * size, Role::Ink);
            if drawn && self.scale > until::PLATFORM {
                sheet.ring(&block(at, Vec2::X, 5.0 * size, 5.0 * size), Role::Ink, 1.5 * size);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::VehicleId;
    use rsz_core::glam::DVec3;
    use rsz_track::Train;

    use super::*;
    use crate::testing::{LINE, World, switch};

    fn roles(shapes: &[Shape]) -> Vec<Role> {
        let mut roles = Vec::new();
        for shape in shapes {
            let (Shape::Line { role, .. } | Shape::Area { role, .. } | Shape::Text { role, .. }) = shape;
            if !roles.contains(role) {
                roles.push(*role);
            }
        }
        roles
    }

    fn texts(shapes: &[Shape]) -> Vec<&str> {
        let text = |shape: &'_ Shape| matches!(shape, Shape::Text { .. });
        (shapes.iter().filter(|shape| text(shape)))
            .map(|shape| match shape {
                Shape::Text { text, .. } => text.as_str(),
                _ => "",
            })
            .collect()
    }

    #[test]
    fn what_is_drawn_goes_by_the_scale_and_the_state() {
        let mut world = World::read(&(LINE.to_owned() + &switch("zw7", 0.0, 300.0)));
        let map = world.map();
        world.network.add_vehicle(
            world.track("t2"),
            VehicleId(1),
            &Train::default(),
            &mut Vec::new(),
        );
        let vehicles = [VehicleMark {
            id: VehicleId(1),
            position: DVec3::new(0.0, 0.0, 190.0),
            front: DVec3::Z,
            length: 16.0,
            label: Some("os101".into()),
            speed: 5.0,
        }];
        let live = world.live(&vehicles);
        let marks = live.marks();
        let draw = |scale| {
            let view = View::new(DVec2::new(0.0, 200.0), scale, [800.0, 800.0]);
            map.draw(&view, &live, &marks, &DrawOptions::default())
        };
        let near = draw(0.3);
        for role in [
            Role::Track,
            Role::Set,
            Role::Occupied,
            Role::Ahead,
            Role::Vehicle,
            Role::Stop,
            Role::Platform,
        ] {
            assert!(roles(&near).contains(&role), "{role:?}");
        }
        assert_eq!(texts(&near), ["os101", "Górna Łąka", "a", "zw7 +"]);
        let far = draw(30.0);
        assert!(!roles(&far).contains(&Role::Stop) && !roles(&far).contains(&Role::Platform));
        assert!(roles(&far).contains(&Role::Occupied));
        assert_eq!(texts(&far)[0], "os101");
        // all of it is in the picture or just beside it
        for shape in &near {
            if let Shape::Line { points, .. } = shape {
                assert!(points.iter().flatten().all(|part| (-13.0..=813.0).contains(part)));
            }
        }
    }

    #[test]
    fn signals_for_the_two_ways_do_not_lie_on_each_other() {
        let text = "
            node -1 0 t track normal 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
                0 0 0 0 0 0 0 0 0 0 0 0 100 0 0 event1 b_info event2 a_info endtrack
            node -1 0 a_sem_mem memcell -2 0 50 SetVelocity 0 0 none endmemcell
            node -1 0 b_sem_mem memcell 2 0 50 SetVelocity -1 -1 none endmemcell
            event a_info getvalues 0 a_sem_mem endevent event b_info getvalues 0 b_sem_mem endevent";
        let world = World::read(text);
        let map = world.map();
        let live = world.live(&[]);
        let view = View::new(DVec2::new(0.0, 50.0), 2.5, [200.0, 200.0]);
        let picture = Picture {
            map: &map,
            view: &view,
            live: &live,
            options: &DrawOptions::default(),
            seen: view.seen(),
            scale: view.scale,
        };
        let [(a, up), (b, down)] = [0, 1].map(|at| picture.signal_sign(&map.signals()[at], 6.0));
        assert!(a.distance(b) > 12.0 && a.x > 100.0 && b.x < 100.0, "{a} {b}");
        assert!(up.y < -0.99 && down.y > 0.99);
    }

    #[test]
    fn hostile_views_do_no_harm() {
        let world = World::read(LINE);
        let (map, live) = (world.map(), world.live(&[]));
        let marks = live.marks();
        for (centre, scale, size) in [
            (DVec2::NAN, 1.0, [100.0; 2]),
            (DVec2::ZERO, 0.0, [0.0; 2]),
            (DVec2::MAX, 1.0, [1e9; 2]),
        ] {
            map.draw(
                &View {
                    centre,
                    scale,
                    turn: 0.0,
                    size,
                },
                &live,
                &marks,
                &DrawOptions {
                    size: 0.0,
                    ..Default::default()
                },
            );
        }
    }
}
