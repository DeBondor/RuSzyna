// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map_objects.h (obstacle), widgets/map.cpp (obstacle_insert_window, obstacle_remove_window)
//! What a dispatcher and an instructor have put into the world: routes from signal to signal and obstacles. How a route is chosen on the
//! map, what it looks like there, and the marks of the obstacles.
//!
//! The crate works no route out. Whoever runs the simulation tells the [`Moment`](crate::Moment) of those which are set and of the one
//! which is being chosen.
//!
//! A route is a tube around its track: whole for trains, in pieces for shunting, with arrows the way it goes once its signal is cleared.
//! Nothing else on the map is a tube, so it is known without its colour.

use rsz_core::glam::{DVec2, DVec3, Vec2};
use rsz_core::{MemCellId, TrackId};
use rsz_track::{MapPath, Network};

use crate::draw::TRACK_WIDTH;
use crate::map::{Live, Map};
use crate::orders::{Doing, Order};
use crate::plan::{plan, world};
use crate::shapes::{MARGIN, Role, Sheet, clipped};
use crate::text::Label;
use crate::under::Thing;

/// How wide the tube of a route is, and what is left free in it, pixels.
const TUBE: f32 = 9.0;
const INSIDE: f32 = 5.6;
/// The pieces of one for shunting.
const SHUNTING_DASH: [f32; 2] = [12.0, 5.0];
/// Of a way which can't be set.
const REFUSED_DASH: [f32; 2] = [4.0, 6.0];
const PROPOSED_WIDTH: f32 = 5.0;
/// An arrow is so large, and stands so far from the next one, pixels.
const ARROW: f32 = 5.0;
const ARROWS_APART: f32 = 64.0;
/// The most arrows of one route in a picture.
const MOST_ARROWS: usize = 200;
/// Two parts of a route this near on the plan go on into each other, metres.
const JOINS: f64 = 2.0;

/// Where a route ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RouteEnd {
    /// At a signal, meant by the memory cell drivers read it from.
    Signal(MemCellId),
    /// At the end of a track, the way the route goes.
    Track(TrackId),
}

/// How far a route is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RouteState {
    /// Its switches are on their way.
    Throwing,
    /// Its signal is cleared.
    Set,
    /// A train is on it.
    Entered,
    /// It was taken back and waits for a train to stop before it.
    TakenBack,
}

impl RouteState {
    fn label(self) -> Label {
        Label::new(match self {
            Self::Throwing => "map.route.throwing",
            Self::Set => "map.route.set",
            Self::Entered => "map.route.entered",
            Self::TakenBack => "map.route.taken_back",
        })
    }
}

/// A stretch of a track on a route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoutePart {
    /// The path.
    pub path: MapPath,
    /// Where the route comes onto it, metres along the path.
    pub from: f64,
    /// Where it leaves it. Less than `from` for one which goes against the path.
    pub to: f64,
}

/// A route which is set.
#[derive(Clone, Debug, PartialEq)]
pub struct LockedRoute {
    /// Its number.
    pub number: u32,
    /// It is for shunting, and not for a train.
    pub shunting: bool,
    /// How far it is.
    pub state: RouteState,
    /// The memory cell of the signal it begins at.
    pub from: MemCellId,
    /// Where it ends.
    pub to: RouteEnd,
    /// What of it is still locked, from its start on.
    pub parts: Vec<RoutePart>,
}

impl LockedRoute {
    /// Whether it has a track.
    pub fn is_over(&self, track: TrackId) -> bool {
        self.parts.iter().any(|part| part.path.track == track)
    }
}

/// A way which is looked at before it is set.
#[derive(Clone, Debug, PartialEq)]
pub struct ProposedRoute {
    /// The way.
    pub parts: Vec<RoutePart>,
    /// It could be set now.
    pub allowed: bool,
}

/// Something an instructor has put onto the track.
#[derive(Clone, Debug, PartialEq)]
pub struct ObstacleMark {
    /// Its number.
    pub number: u32,
    /// What it is called.
    pub name: String,
    /// Where it is.
    pub position: DVec3,
    /// A train ran into it.
    pub hit: bool,
}

/// What of all this there is at a moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dispatched {
    /// The routes.
    pub routes: Vec<LockedRoute>,
    /// The way which is being chosen.
    pub proposed: Option<ProposedRoute>,
    /// The obstacles.
    pub obstacles: Vec<ObstacleMark>,
}

/// Nobody has done anything.
static NOTHING: Dispatched = Dispatched {
    routes: Vec::new(),
    proposed: None,
    obstacles: Vec::new(),
};

impl<'a> Live<'a> {
    /// The routes and the obstacles. None in a world without a [`Moment`](crate::Moment).
    pub fn dispatched(&self) -> &'a Dispatched {
        self.moment.map_or(&NOTHING, |moment| moment.dispatched())
    }
}

impl Order {
    /// Has a route set.
    pub fn set_route(shunting: bool, from: MemCellId, to: RouteEnd) -> Self {
        let key = if shunting {
            "map.order.route_shunting"
        } else {
            "map.order.route_train"
        };
        Self::new(Doing::SetRoute { shunting, from, to }, Label::new(key))
    }

    /// Has a route taken back.
    pub fn take_back(route: &LockedRoute) -> Self {
        Self::new(
            Doing::TakeBack(route.number),
            Label::new("map.order.take_back").with("number", route.number),
        )
    }
}

impl Map {
    /// The memory cell of a signal a route can begin at. None for one no track leads past, and for the disc of a level crossing.
    pub fn route_start(&self, signal: usize, live: &Live<'_>) -> Option<MemCellId> {
        let signal = self.signals.get(signal)?;
        let is_crossing = matches!(live.aspect(signal), crate::Aspect::Crossing { .. });
        (!signal.places.is_empty() && !is_crossing).then_some(signal.cell)
    }

    /// Where a route from a signal is to end when these things are under the mouse, the nearest first: at the first signal among them, or
    /// else at the track. The error is what to tell the player.
    pub fn route_end(
        &self,
        from: MemCellId,
        things: impl IntoIterator<Item = Thing>,
    ) -> Result<RouteEnd, Label> {
        let mut end = Err(Label::new("map.route.no_end"));
        for thing in things {
            match thing {
                Thing::Signal(at) => {
                    let Some(signal) = self.signals.get(at) else {
                        continue;
                    };
                    if signal.cell == from {
                        return Err(Label::new("map.route.same_signal"));
                    }
                    if signal.places.is_empty() {
                        return Err(Label::new("map.route.unread").with("name", &signal.name));
                    }
                    return Ok(RouteEnd::Signal(signal.cell));
                }
                Thing::Track(path) => end = Ok(RouteEnd::Track(path.track)),
                _ => {}
            }
        }
        end
    }

    fn signal_name(&self, cell: MemCellId) -> &str {
        let signal = self.signals.iter().find(|signal| signal.cell == cell);
        signal.map_or("?", |signal| &*signal.name)
    }

    /// What a route is called: its two ends.
    pub fn route_name(&self, network: &Network, from: MemCellId, to: RouteEnd) -> String {
        let end = match to {
            RouteEnd::Signal(cell) => self.signal_name(cell),
            RouteEnd::Track(track) => {
                let name = network.track(track).and_then(|track| track.name.as_deref());
                name.filter(|name| *name != "none").unwrap_or("?")
            }
        };
        format!("{} \u{2192} {end}", self.signal_name(from))
    }

    /// What there is to say of a route in the details of its signals and tracks, and to do with it.
    pub(crate) fn of_route(&self, route: &LockedRoute, live: &Live<'_>) -> ([Label; 2], Option<Order>) {
        let key = if route.shunting {
            "map.route.shunting"
        } else {
            "map.route.train"
        };
        let name = self.route_name(live.network, route.from, route.to);
        let title = Label::new(key).with("number", route.number).with("name", name);
        let order = (route.state != RouteState::TakenBack).then(|| Order::take_back(route));
        ([title, route.state.label()], order)
    }

    /// The point of the rails of a path which is nearest to a point of the plan: where an obstacle is put down.
    pub fn on_rail(&self, network: &Network, path: MapPath, point: DVec2) -> Option<DVec3> {
        let track = network.track(path.track)?;
        let segment = track.paths.get(usize::from(path.path))?;
        let mut height = segment.point(0.5).y;
        let mut found = None;
        // the plan doesn't tell how high it is: on a slope the first look is a little aside
        for _ in 0..2 {
            let on = segment.point(segment.nearest(world(point, height)));
            height = on.y;
            found = Some(on);
        }
        found.filter(|on| on.is_finite())
    }

    /// The lines of a route on the plan, the way it goes. Where the tracks don't meet, as at a turntable, another line begins.
    pub(crate) fn route_lines(&self, network: &Network, parts: &[RoutePart]) -> Vec<Vec<DVec2>> {
        let mut lines: Vec<Vec<DVec2>> = Vec::new();
        for part in parts {
            let track = network.track(part.path.track);
            let segment = track.and_then(|track| track.paths.get(usize::from(part.path.path)));
            let (Some(points), Some(segment)) = (self.line(part.path), segment) else {
                continue;
            };
            let long = segment.length().max(1e-6);
            let piece = stretch(points, part.from / long, part.to / long);
            let Some(first) = piece.first() else { continue };
            match lines.last_mut() {
                Some(line) if line.last().is_some_and(|last| last.distance(*first) < JOINS) => {
                    line.extend(&piece[1..]);
                }
                _ => lines.push(piece),
            }
        }
        lines
    }
}

/// The part of a line between two shares of its length, turned round where the first one is the larger.
pub(crate) fn stretch(points: &[DVec2], from: f64, to: f64) -> Vec<DVec2> {
    let whole: f64 = points.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    let (low, high) = (
        from.min(to).clamp(0.0, 1.0) * whole,
        from.max(to).clamp(0.0, 1.0) * whole,
    );
    let mut piece: Vec<DVec2> = Vec::new();
    let mut along = 0.0;
    for pair in points.windows(2) {
        let long = pair[0].distance(pair[1]);
        let (start, end) = ((low - along).max(0.0), (high - along).min(long));
        along += long;
        if long <= 0.0 || start > end {
            continue;
        }
        for at in [start, end] {
            let point = pair[0].lerp(pair[1], at / long);
            if piece
                .last()
                .is_none_or(|last| last.distance_squared(point) > 1e-12)
            {
                piece.push(point);
            }
        }
    }
    if from > to {
        piece.reverse();
    }
    piece
}

/// How a line of a route looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RouteLook {
    Locked { shunting: bool, cleared: bool },
    Proposed { allowed: bool },
}

impl RouteLook {
    pub fn of(route: &LockedRoute) -> Self {
        Self::Locked {
            shunting: route.shunting,
            cleared: matches!(route.state, RouteState::Set | RouteState::Entered),
        }
    }
}

impl Sheet {
    /// A line of a route, in pixels from its start on.
    pub fn route(&mut self, points: &[Vec2], look: RouteLook, size: f32) {
        let mut line = |role, width: f32, dash: Option<[f32; 2]>| {
            let dash = dash.map(|dash| dash.map(|part| part * size));
            self.line(points.iter().copied(), role, width * size, dash);
        };
        let (role, arrows) = match look {
            RouteLook::Locked { shunting, cleared } => {
                let (role, dash) = match shunting {
                    true => (Role::Shunting, Some(SHUNTING_DASH)),
                    false => (Role::Route, None),
                };
                line(role, TUBE, dash);
                line(Role::Paper, INSIDE, None);
                line(Role::Track, TRACK_WIDTH, None);
                (role, cleared)
            }
            RouteLook::Proposed { allowed } => {
                line(
                    Role::Highlight,
                    PROPOSED_WIDTH,
                    (!allowed).then_some(REFUSED_DASH),
                );
                (Role::Highlight, allowed)
            }
        };
        if arrows {
            self.arrows(points, role, size);
        }
    }

    /// Arrows along a line, the first one half a step from its start. A short line has one in its middle.
    fn arrows(&mut self, points: &[Vec2], role: Role, size: f32) {
        let whole: f32 = points.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
        let step = ARROWS_APART * size;
        if !whole.is_finite() || !step.is_finite() || step <= 0.0 || whole < 3.0 * ARROW * size {
            return;
        }
        let mut next = 0.5 * step.min(whole);
        let (mut along, mut count) = (0.0_f32, 0);
        for pair in points.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let long = from.distance(to);
            if long <= 0.0 {
                continue;
            }
            let way = (to - from) / long;
            let [seen, _] = clipped(from, to, self.size);
            // what lies before the edge of the picture is passed over at once
            let skipped = ((along + seen.distance(from) - next) / step).ceil().max(0.0);
            next += skipped * step;
            while next < along + long && count < MOST_ARROWS {
                let at = from + way * (next - along);
                if at.cmplt(Vec2::splat(-MARGIN - 1.0)).any()
                    || at.cmpgt(Vec2::from(self.size) + MARGIN + 1.0).any()
                {
                    // the rest of this stretch is out of it, too
                    next += ((along + long - next) / step).floor() * step + step;
                    break;
                }
                let across = Vec2::new(-way.y, way.x);
                let corner = |ahead: f32, aside: f32| at + (way * ahead + across * aside) * ARROW * size;
                self.mark(&[corner(1.1, 0.0), corner(-0.8, 0.9), corner(-0.8, -0.9)], role);
                count += 1;
                next += step;
            }
            along += long;
        }
    }

    /// The mark of an obstacle: a triangle on its corner, hollow once a train ran into it.
    pub fn obstacle(&mut self, at: Vec2, hit: bool, size: f32) {
        let corners = [[-1.0, -0.8], [1.0, -0.8], [0.0, 1.0]].map(|corner| at + Vec2::from(corner) * size);
        if hit {
            self.ring(&corners, Role::Warning, (0.3 * size).clamp(1.0, 3.0));
        } else {
            self.mark(&corners, Role::Warning);
        }
    }
}

/// Where an obstacle is on the plan.
pub(crate) fn place_of(obstacle: &ObstacleMark) -> DVec2 {
    plan(obstacle.position)
}

#[cfg(test)]
mod tests;
