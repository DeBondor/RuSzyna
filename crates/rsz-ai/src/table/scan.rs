// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/routescan.cpp
//! Going along the way of the train, from its rear to as far as the driver looks, and putting what matters into the table.

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, TrackId, VehicleId};
use rsz_dynamics::derailment::{self, curve_limit, curve_speed, trusted_speed};
use rsz_physics::collisions::derailment_state;
use rsz_physics::settings::DerailmentModel;
use rsz_scenery::{TrackKind, Way};
use rsz_track::fork::leaving_path;
use rsz_track::{Network, Over, Segment, Track, Turning};

use super::watch::Watched;
use super::{PointFlags, Source, SpeedPoint};
use crate::command::Reading;
use crate::driver::Driver;
use crate::orders::Orders;
use crate::powerless_section::Running;
use crate::scene::{Scene, SignId};
use crate::signal_passing;
use crate::signal_scope::SpeedEnd;
use crate::state::{NO_MOVEMENT, least_speed};
use crate::told::{SignalPassed, Told};

/// How many tracks beside the scanned one an event is looked for on.
const MOST_NEIGHBOURS: u32 = 3;
/// The most tracks of one look: the content of a scenery may have them a millimetre long.
const MOST_TRACKS: usize = 10_000;
/// A place this far past the end of a road, the way it goes, is beyond the crossing there \[m\].
const PAST_ENTRY: f64 = 3.0;
/// How far from the middle of a road a sign of it may be \[m\].
const ROADSIDE: f64 = 15.0;

/// Where the search is (`RouteTraceState`).
struct Trace {
    track: Option<TrackId>,
    /// Along it to its end, not to its start.
    forwards: bool,
    /// The length of the track the way of the train.
    length: f64,
    /// How far ahead of the head the nearer end of the track is \[m\].
    distance: f64,
    /// How far to go \[m\].
    range: f64,
}

/// The path of a track as it is set now, with the way over a crossing of roads if it was picked.
fn set_path(network: &Network, id: TrackId, track: &Track, route: i8) -> u8 {
    match track.kind {
        TrackKind::Switch => network.state(id).set & 1,
        TrackKind::Cross => Over::from_number(route).map_or(0, |over| over.path),
        TrackKind::Plain | TrackKind::Table => 0,
    }
}

/// The length of a track as it is set now \[m\] (`Length`).
pub(crate) fn length_as_set(network: &Network, id: TrackId, route: i8) -> f64 {
    network.track(id).map_or(0.0, |track| {
        track.path(set_path(network, id, track, route)).length()
    })
}

/// The next track over an end of a path, and whether it is gone along to its end.
fn onward(network: &Network, id: TrackId, path: u8, forwards: bool) -> Option<(TrackId, bool)> {
    let (link, turns) = network.onward(id, path, u8::from(forwards))?;
    // the way over a crossing is only picked there, and the direction with it
    let onto_crossing = network
        .track(link.track)
        .is_some_and(|track| track.kind == TrackKind::Cross);
    Some((
        link.track,
        if turns && !onto_crossing {
            !forwards
        } else {
            forwards
        },
    ))
}

/// How far from the scanned end of a path a place is, by the point of the path nearest to it (`ProjectEventOnTrack`).
fn project(path: &Segment, place: DVec3, forwards: bool) -> f64 {
    let nearest = path.nearest(place);
    (if forwards { nearest } else { 1.0 - nearest }) * path.length()
}

/// The way from the entry of a crossing of roads to a place beside one of the roads out of it, 0 with none beside them \[m\]
/// (`distanceBeyondCrossroads`). The way over isn't picked yet, so the road is the one the place lies by, and the crossing is
/// taken straight. `inner` is on the road he comes by, a little before its end at `entry`.
///
/// REF counted to the crossing only, and a car stopped before it for a signal past it (pull request 588).
fn beyond_crossing(network: &Network, crossing: TrackId, inner: DVec3, entry: DVec3, place: DVec3) -> f64 {
    // a signal at the corner before the crossing lies by a road to the side too, and is to be stopped at before it: those beyond
    // it are well past the end of his road, the way it goes
    let ahead = entry - inner;
    if (place - entry).dot(ahead) < PAST_ENTRY * ahead.length() {
        return 0.0;
    }
    let roads = network.track(crossing).map_or(0, Track::roads);
    let (mut distance, mut nearest) = (0.0, ROADSIDE);
    // the start of a way over it and the end of another one are at each of the roads
    let ends: &[(u8, u8)] = if roads == 4 {
        &[(0, 0), (0, 1), (1, 0), (1, 1)]
    } else {
        &[(0, 0), (0, 1), (1, 0)]
    };
    for (way, end) in ends {
        let Some((id, road)) = network
            .onward(crossing, *way, *end)
            .and_then(|(link, _)| Some((link.track, network.track(link.track)?)))
        else {
            continue;
        };
        let path = road.path(set_path(network, id, road, 0));
        let ends = [path.end(0), path.end(1)];
        let far = ends.map(|end| end.distance(entry));
        if far[0].min(far[1]) < 0.1 {
            // the one he comes by
            continue;
        }
        let from_start = far[0] < far[1];
        let position = path.nearest(place);
        let along = (if from_start { position } else { 1.0 - position }) * path.length();
        let aside = path.point(position).distance(place);
        if along < 1.0 || aside >= nearest {
            // on the crossing or before it, or beside another road
            continue;
        }
        nearest = aside;
        distance = far[usize::from(!from_start)] + along;
    }
    distance
}

/// The search for how far ahead an event is, whose place is beside this track or one of its neighbours
/// (`GetDistanceToEvent`). It walks along the path in steps of about a metre for as long as it comes nearer.
fn distance_to(
    network: &Network,
    track: Option<TrackId>,
    place: DVec3,
    forwards: bool,
    start: f64,
    iteration: u32,
    back: bool,
) -> f64 {
    let Some((id, owner)) = track.and_then(|id| Some((id, network.track(id)?))) else {
        return start;
    };
    let set = set_path(network, id, owner, 0);
    let path = owner.path(set);
    let length = path.length();
    if length.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return start;
    }
    let step = 1.0 / length;
    let along = if forwards { step } else { -step };
    let mut position = if forwards { 0.0 } else { 1.0 };
    let far = |position: f64| (place - path.point(position)).length_squared();
    let mut steps = 0;
    let mut before;
    let mut now = far(position);
    loop {
        before = now;
        position += along;
        now = far(position);
        steps += 1;
        let on_path = position >= step && position <= 1.0 - step;
        if before.partial_cmp(&now) != Some(std::cmp::Ordering::Greater) || !on_path {
            break;
        }
    }
    let at_once = steps == 1;
    if (at_once || position <= step || position > 1.0 - step) && iteration < MOST_NEIGHBOURS {
        // it is beside another track: the one before, if the very first step led away from it
        let forwards = if at_once { !forwards } else { forwards };
        let segment = if back { -length } else { length };
        let start = start + if at_once { 0.0 } else { segment };
        let next = onward(network, id, set, forwards);
        if let Some((crossing, _)) = next.filter(|(next, _)| is_crossing(network, *next)) {
            // which way over a crossing isn't known yet, so the search doesn't go on past the roads out of it
            let inner = path.point(if forwards { 1.0 - step } else { step });
            let entry = path.end(usize::from(forwards));
            let crossed = if at_once {
                0.0
            } else {
                beyond_crossing(network, crossing, inner, entry, place)
            };
            return start + if back { -crossed } else { crossed };
        }
        let forwards = next.map_or(forwards, |(_, forwards)| forwards);
        return distance_to(
            network,
            next.map(|(next, _)| next),
            place,
            forwards,
            start,
            iteration + 1,
            at_once,
        );
    }
    position -= along;
    if !forwards {
        position = 1.0 - position;
    }
    let (position, start) = if back {
        (1.0 - position, start - length)
    } else {
        (position, start)
    };
    start + length * position
}

impl Driver {
    /// The path of a switch the train runs on, where that isn't the one the switch is set to: of the axle on it nearest to the
    /// head (`TableTrainPath`).
    fn path_of_train(&self, scene: &Scene<'_, '_>, id: TrackId) -> Option<u8> {
        if scene.around.network.track(id)?.kind != TrackKind::Switch {
            return None;
        }
        let head = scene.position(self.train.ends[End::Front]);
        let mut nearest: Option<(f64, u8)> = None;
        for vehicle in scene.from_head(self.train.ends[End::Front]) {
            for axle in scene.vehicle(vehicle)?.axles() {
                if axle.track() != Some(id) {
                    continue;
                }
                let distance = axle.placement().position.distance(head);
                if nearest.is_none_or(|(best, _)| distance < best) {
                    nearest = Some((distance, axle.path()));
                }
            }
            if vehicle == self.train.ends[End::Rear] {
                break;
            }
        }
        leaving_path(nearest.map(|(_, path)| path), scene.around.network.state(id).set)
    }

    /// The path of a track the train goes along.
    fn path_along(&self, scene: &Scene<'_, '_>, id: TrackId, route: i8) -> u8 {
        self.path_of_train(scene, id).unwrap_or_else(|| {
            let network = scene.around.network;
            network
                .track(id)
                .map_or(0, |track| set_path(network, id, track, route))
        })
    }

    /// The length of a track the way the train runs on it \[m\] (`TableTrackLength`).
    fn length_along(&self, scene: &Scene<'_, '_>, id: TrackId, route: i8) -> f64 {
        let path = self.path_along(scene, id, route);
        scene
            .around
            .network
            .track(id)
            .map_or(0.0, |track| track.path(path).length())
    }

    /// Whether a switch behind the head was thrown under the axles of the train, or before the first of them came to it, and not
    /// by the axles which ran onto it from its frog (`TableSwitchThrownUnder`).
    fn was_thrown_under(&self, scene: &Scene<'_, '_>, id: TrackId) -> bool {
        if scene
            .around
            .network
            .track(id)
            .is_none_or(|track| track.kind != TrackKind::Switch)
        {
            return false;
        }
        let train = scene.from_head(self.train.ends[End::Front]);
        let axles = || {
            let vehicles = train.iter().filter_map(|vehicle| scene.vehicle(*vehicle));
            vehicles.flat_map(|vehicle| vehicle.axles())
        };
        if axles().any(|axle| axle.track() == Some(id)) {
            // the axles on it keep to their way: it matters when that of the first one is the other one now
            return self.path_of_train(scene, id).is_some();
        }
        // with none on it the head comes onto it yet, unless the train is past it: then the last axles over it remember
        !axles().any(|axle| axle.memory().path_of(id).is_some())
    }

    /// Fills the table from the rear of the train on, or goes on from where the last look ended (`TableTraceRoute`).
    fn trace_route(&mut self, scene: &mut Scene<'_, '_>, range: f64) {
        let network = scene.around.network;
        let trace = if self.table.direction == self.assignment.direction {
            self.continue_trace(scene, range)
        } else {
            self.begin_trace(scene, range)
        };
        let Some(mut trace) = trace else { return };
        if self.table.direction == 0 {
            return;
        }
        for _ in 0..MOST_TRACKS {
            if trace.distance >= trace.range {
                break;
            }
            let Some(id) = trace.track else { break };
            if trace.track != self.table.last_track {
                self.trace_new_track(scene, &mut trace, id);
            }
            trace.distance += trace.length;
            self.table.last_track = trace.track;
            self.table.last_velocity = network.velocity(id);
            let route = self.route_at_end(id);
            let over = Over::from_number(route);
            let path = self.path_along(scene, id, route);
            // off a crossing by the end of the way picked over it
            let forwards = over
                .filter(|_| is_crossing(network, id))
                .map_or(trace.forwards, |over| over.forwards);
            match onward(network, id, path, forwards) {
                Some((next, forwards)) => {
                    trace.track = Some(next);
                    trace.forwards = forwards;
                    self.trace_next_track(scene, &mut trace, id, next);
                }
                None => {
                    self.trace_end(scene, &trace, id);
                    return;
                }
            }
        }
        // where the search ended, for the next look
        let flags = if trace.forwards {
            PointFlags::NONE
        } else {
            PointFlags::REVERSE
        };
        self.table
            .points
            .push(SpeedPoint::of_track(network, trace.track, trace.distance, flags));
    }

    /// The way over a crossing picked for the last place of the table, if that is its place.
    fn route_at_end(&self, id: TrackId) -> i8 {
        self.table
            .points
            .iter()
            .rev()
            .find(|point| point.track() == Some(id))
            .map_or(0, |point| point.route)
    }

    /// Begins anew from the track under the rear of the train (`traceRouteStart`).
    fn begin_trace(&mut self, scene: &Scene<'_, '_>, range: f64) -> Option<Trace> {
        self.table.clear();
        if self.speeds.signal_last == 0.0 {
            // a signal overrun at stop is no reason not to go back
            self.speeds.signal_last = -1.0;
        }
        // which switches the last signal has isn't known any more
        self.speeds.signal_speed_end = SpeedEnd::Unknown;
        self.table.direction = self.assignment.direction;
        let rear = scene.vehicle(self.train.ends[End::Rear])?;
        let axle = rear.axle();
        let id = axle.track()?;
        let forwards = axle.forwards() == rear.state.along;
        let route = if is_crossing(scene.around.network, id) {
            Over {
                path: axle.path(),
                forwards,
            }
            .number()
        } else {
            0
        };
        let length = self.length_along(scene, id, route);
        // what of the track is behind the axle
        let mut covered = if forwards {
            axle.distance()
        } else {
            length - axle.distance()
        };
        // the search begins at the end of the vehicle, not at its axle. The ends are moved aside with the vehicle, the axles not
        let across = scene
            .body(rear.id())
            .map_or(0.0, |body| body.state.body.offset_across);
        covered -=
            (axle.placement().position - rear.end(rear.rearward()) + rear.state.frame.left * across).length();
        self.table.moved = 0.0;
        Some(Trace {
            track: Some(id),
            forwards,
            length,
            distance: -self.train.length - covered,
            range,
        })
    }

    /// Goes on from the last place of the table (`traceRouteContinue`). None: there is nothing to look at.
    fn continue_trace(&mut self, scene: &Scene<'_, '_>, range: f64) -> Option<Trace> {
        if self.table.direction == 0 {
            return None;
        }
        use PointFlags as F;
        let orders = self.assignment.list.current();
        let stop = self
            .table
            .next_stop_signal
            .and_then(|index| self.table.points.get(index));
        if let Some(stop) = stop.filter(|stop| stop.velocity == 0.0) {
            // nothing beyond a signal at stop matters yet
            if orders.any(Orders::OBEY_TRAIN) && stop.flags.any(F::SIGNAL) {
                return None;
            }
            if !orders.any(Orders::TRAIN)
                && stop
                    .flags
                    .any(F::SIGNAL.with(F::SHUNT_SIGNAL).with(F::OUTSIDE_STATION))
            {
                return None;
            }
        }
        let last = *self.table.points.last()?;
        let id = last.track()?;
        Some(Trace {
            track: Some(id),
            forwards: !last.flags.any(F::REVERSE),
            length: self.length_along(scene, id, last.route),
            distance: last.distance,
            range,
        })
    }

    /// A track the search comes to for the first time: its events, and itself where it matters (`traceRouteNewTrack`).
    fn trace_new_track(&mut self, scene: &mut Scene<'_, '_>, trace: &mut Trace, id: TrackId) {
        use PointFlags as F;
        if scene.around.settings.tells_route {
            scene.tell(self.vehicle, Told::Traced(id));
        }
        for event in scene.around.signs.of_track(id, trace.forwards) {
            if self.table.lacks(event, trace.distance)
                && let Some(reading) = scene.around.signs.read(event)
            {
                self.trace_event(scene, trace, id, event, &reading);
            }
        }
        let network = scene.around.network;
        let Some(track) = network.track(id) else { return };
        let curve = self.curve_limit(scene, id);
        let velocity = network.velocity(id);
        let radius = |id: TrackId| {
            network.track(id).map_or(0.0, |track| {
                track.radii[usize::from(set_path(network, id, track, 0) & 1)]
            })
        };
        // a track which events, a driver or a vehicle can change
        let changes = track.kind != TrackKind::Plain
            || track.overhead > 0.0
            || network.state(id).damage & 128 != 0
            || scene.around.signs.changes_speed(id);
        let reverse = if trace.forwards { F::NONE } else { F::REVERSE };
        let counts = F::ENABLED.with(reverse);
        // the current is shut off before it
        let powerless = scene.around.settings.powerless_ahead && track.overhead >= 0.0;
        if velocity == 0.0 || changes || powerless || velocity != self.table.last_velocity {
            let mut point = SpeedPoint::of_track(network, Some(id), trace.distance, counts);
            point.limit_curve(curve);
            if track.kind == TrackKind::Cross {
                self.pick_way_over(scene, trace, id, &mut point);
            }
            self.table.points.push(point);
        } else if radius(id) != 0.0
            || self.table.last_track.is_some_and(|last| radius(last) != 0.0)
            || curve >= 0.0
        {
            // the end of a curve matters too
            let mut point = SpeedPoint::of_track(network, Some(id), trace.distance, counts.with(F::CURVE));
            point.limit_curve(curve);
            self.table.points.push(point);
        } else if track.way == Way::Rail {
            // only tracks of railways can be closed
            self.table.watched.push(Watched {
                track: id,
                distance: trace.distance,
                forwards: trace.forwards,
            });
        }
    }

    /// Picks the way over a crossing (`traceRouteCrossing`): it is drawn.
    fn pick_way_over(
        &mut self,
        scene: &Scene<'_, '_>,
        trace: &mut Trace,
        id: TrackId,
        point: &mut SpeedPoint,
    ) {
        let network = scene.around.network;
        // at a bay for the buses those the computer drives turn into it, and nobody else does
        let stops = !self.person
            && network.track(id).is_some_and(|track| track.bus_fork)
            && (scene.body(self.vehicle)).is_some_and(|body| body.definition.fiz.is_public_transport());
        let picked = self.table.last_track.and_then(|last| {
            let route = self.route_at_end(last);
            let end = Over::from_number(route)
                .filter(|_| is_crossing(network, last))
                .map_or(trace.forwards, |over| over.forwards);
            let (entry, _) = network.onward(last, self.path_along(scene, last, route), u8::from(end))?;
            let turning = if stops {
                Turning::Right
            } else {
                network.draw_way(id, &mut || self.dice.unit())?
            };
            network.way_over(id, entry, turning)
        });
        // a car which starts on a crossing keeps to the way it stands on
        let over = picked.or_else(|| {
            let vehicle = scene.vehicle(self.train.ends[End::Rear])?;
            let axle = vehicle.axle();
            (axle.track() == Some(id)).then(|| Over {
                path: axle.path(),
                forwards: trace.forwards,
            })
        });
        point.route = over.map_or(0, Over::number);
        trace.forwards = point.route >= 0;
        point.flags.set(PointFlags::REVERSE, !trace.forwards);
        trace.length = self.length_along(scene, id, point.route);
    }

    /// Puts an event of a track into the table (`traceRouteEvent`).
    fn trace_event(
        &mut self,
        scene: &Scene<'_, '_>,
        trace: &mut Trace,
        id: TrackId,
        event: SignId,
        reading: &Reading,
    ) {
        let network = scene.around.network;
        let distance = if reading.of_road {
            // these lie on the lane, and lanes can be shorter than the steps of the search
            let path = network
                .track(id)
                .map(|track| track.path(set_path(network, id, track, 0)));
            trace.distance + path.map_or(0.0, |path| project(path, reading.position, trace.forwards))
        } else {
            distance_to(
                network,
                Some(id),
                reading.position,
                trace.forwards,
                trace.distance,
                0,
                false,
            )
        };
        let standing = scene
            .body(self.vehicle)
            .is_none_or(|body| body.speed() < NO_MOVEMENT);
        let orders = self.assignment.list.current();
        let (point, stops) =
            SpeedPoint::of_event(event, reading, distance, self.train.length, orders, standing);
        self.table.points.push(point);
        let place = self.table.last();
        if stops {
            // no need to look beyond it
            trace.range = point.distance;
            self.table.next_stop_signal = place;
            self.table.next_signal = self.table.next_signal.or(place);
        } else if point.is_signal_for(orders) && self.table.next_signal.is_none() {
            self.table.next_signal = place;
        }
    }

    /// The search goes over to the next track: the one left goes into the table where the limit ends on it
    /// (`traceRouteNextTrack`).
    fn trace_next_track(&mut self, scene: &Scene<'_, '_>, trace: &mut Trace, last: TrackId, next: TrackId) {
        use PointFlags as F;
        let network = scene.around.network;
        if self.table.points.last().is_some_and(SpeedPoint::is_rails_end) {
            // the rails don't end there any more: a turntable has joined them, or a switch was thrown
            self.table.points.pop();
        }
        let (before, after) = (network.velocity(last), network.velocity(next));
        if before > 0.0 && (before < after || after < 0.0) {
            match self
                .table
                .points
                .last_mut()
                .filter(|point| point.track() == Some(last))
            {
                Some(point) => point.flags = point.flags.with(F::ENABLED),
                None => {
                    // against its direction, if the next one is joined to its start
                    let joined_by_end = network
                        .onward(next, self.path_along(scene, next, 0), u8::from(!trace.forwards))
                        .is_some_and(|(link, _)| link.end == 1);
                    let flags = if joined_by_end {
                        F::ENABLED
                    } else {
                        F::ENABLED.with(F::REVERSE)
                    };
                    let curve = self.curve_limit(scene, last);
                    let mut point =
                        SpeedPoint::of_track(network, Some(last), trace.distance - trace.length, flags);
                    point.limit_curve(curve);
                    self.table.points.push(point);
                }
            }
        }
        trace.length = self.length_along(scene, next, 0);
    }

    /// There is no next track: the last one is the end of the way (`traceRouteEnd`).
    fn trace_end(&mut self, scene: &Scene<'_, '_>, trace: &Trace, last: TrackId) {
        use PointFlags as F;
        let network = scene.around.network;
        let curve = self.curve_limit(scene, last);
        if network.track(last).is_some_and(|track| track.way == Way::Rail) {
            self.trace_rails_end(network, trace, last, curve);
            return;
        }
        let ends = F::ENABLED.with(F::TRACK_END);
        match self.table.points.last_mut() {
            Some(point) if point.track() == Some(last) => {
                // vehicles don't stop before a portal, they leave through it
                if !network.track(last).is_some_and(|track| track.portal) {
                    point.flags = point.flags.with(ends);
                    point.limit_curve(curve);
                }
            }
            Some(point) if point.flags.has(ends) => {}
            _ => {
                let flags = if trace.forwards {
                    ends
                } else {
                    ends.with(F::REVERSE)
                };
                let mut point =
                    SpeedPoint::of_track(network, Some(last), trace.distance - trace.length, flags);
                point.limit_curve(curve);
                self.table.points.push(point);
            }
        }
    }

    /// The rails end after this track (`traceRouteRailwayEnd`).
    fn trace_rails_end(&mut self, network: &Network, trace: &Trace, last: TrackId, curve: f64) {
        use PointFlags as F;
        let track = match self.table.points.last_mut() {
            Some(point) if point.is_rails_end() => {
                // known already. A switch with nothing past either of its ways may have been thrown
                point.beyond = length_as_set(network, last, 0);
                return;
            }
            Some(point) if point.track() == Some(last) => {
                // vehicles don't stop before a portal, they leave through it
                if network.track(last).is_some_and(|track| track.portal) {
                    return;
                }
                point.flags = point.flags.with(F::ENABLED);
                point
            }
            _ => {
                let mut flags = F::ENABLED;
                flags.set(F::REVERSE, !trace.forwards);
                let distance = trace.distance - trace.length;
                let points = &mut self.table.points;
                points.push(SpeedPoint::of_track(network, Some(last), distance, flags));
                let Some(point) = points.last_mut() else { return };
                point
            }
        };
        track.limit_curve(curve);
        let distance = track.distance;
        let end = SpeedPoint::rails_end(network, last, distance, !trace.forwards);
        self.table.points.push(end);
    }

    /// The speed the computer keeps to on the curve of a track without a limit \[km/h\]: the lowest its vehicles take there.
    /// Under 0 for none: a person drives, the model of derailments doesn't know curves, the track has a limit, or is straight, a
    /// switch or a road (`curveSpeedLimit`).
    pub(crate) fn curve_limit(&self, scene: &Scene<'_, '_>, id: TrackId) -> f64 {
        let network = scene.around.network;
        let vehicles = scene.around.vehicles.fleet();
        let Some(track) = network.track(id) else {
            return -1.0;
        };
        if vehicles.settings().derailment != DerailmentModel::Physical
            || self.person
            || track.way != Way::Rail
            || track.kind != TrackKind::Plain
            || network.state(id).velocity >= 0.0
        {
            return -1.0;
        }
        let radius = track.tightest_radius(0);
        if radius == 0.0 {
            return -1.0;
        }
        // with the cant both its ends have at the least
        let [first, second] = track.path(0).rolls().map(|roll| f64::from(roll.abs()));
        let curve = derailment::TrackState {
            radius,
            cant: first.min(second),
            gauge: f64::from(track.width),
            ..derailment::TrackState::default()
        };
        // one which takes the train at the trusted speed of its highest speed needs no limit
        let fastest = trusted_speed(self.train.max_speed).unwrap_or(720.0) / 3.6;
        let limit_of = |vehicle: VehicleId| {
            let vehicle = vehicles.vehicle(vehicle)?;
            let state = derailment_state(vehicle.definition(), &vehicle.state);
            curve_limit(curve_speed(&state, &curve, fastest)? * 3.6)
        };
        let train = scene.from_head(self.train.ends[End::Front]);
        train.into_iter().filter_map(limit_of).fold(-1.0, least_speed)
    }

    /// Takes the limits of the curves of the table anew, for the train and the driver of now (`limitCurves`).
    pub(crate) fn limit_curves(&mut self, scene: &Scene<'_, '_>) {
        for index in 0..self.table.points.len() {
            let point = &self.table.points[index];
            if let Some(track) = point.track().filter(|_| !point.is_rails_end()) {
                let limit = self.curve_limit(scene, track);
                self.table.points[index].limit_curve(limit);
            }
        }
    }

    /// Looks along the way, and for the sections without power on it (`scan_route`).
    pub(crate) fn scan_route(&mut self, scene: &mut Scene<'_, '_>, range: f64) {
        self.check_table(scene, range);
        self.scan_powerless_section(scene);
    }

    /// What is in the table comes nearer, and what lies farther on is added (`TableCheck`).
    pub(crate) fn check_table(&mut self, scene: &mut Scene<'_, '_>, range: f64) {
        if self.table.direction != self.assignment.direction {
            self.trace_route(scene, range);
            self.table.sort();
            return;
        }
        if self.table.direction == 0 {
            return;
        }
        let distance = std::mem::take(&mut self.table.moved);
        for point in &mut self.table.points {
            point.come_nearer(distance);
        }
        self.table
            .watch(scene.around.network, distance, self.train.length);
        let Some(last) = self.table.last() else { return };
        for index in 0..last {
            if self.check_point(scene, index, range) {
                break;
            }
        }
        let Some(last) = self.table.last() else { return };
        let was_behind = self.table.points[last].flags.any(PointFlags::ELAPSED);
        self.update_point(scene, last);
        // the search doesn't go past a signal at stop, so it often is the last one
        self.check_signal_passed(scene, last, was_behind);
        if self.table.points[last].distance < range {
            self.trace_route(scene, range);
            self.table.sort();
        }
        self.table.purge();
    }

    fn update_point(&mut self, scene: &Scene<'_, '_>, index: usize) -> bool {
        let signs = &*scene.around.signs;
        self.table.points[index].update(scene.around.network, |event| signs.read(event))
    }

    /// Looks at a place of the table again (`tableCheckPoint`). Returns true when the way was searched anew, so that the places
    /// after it are new.
    fn check_point(&mut self, scene: &mut Scene<'_, '_>, index: usize, range: f64) -> bool {
        use PointFlags as F;
        let Some(before) = self.table.points.get(index).copied() else {
            return true;
        };
        if !before.flags.any(F::ENABLED) {
            return false;
        }
        let mut thrown = self.update_point(scene, index);
        let flags = self.table.points[index].flags;
        if !thrown && flags.any(F::SWITCH) && flags.any(F::SWITCH_STATE) != before.flags.any(F::SWITCH_STATE)
        {
            // a switch the head is past
            thrown = before
                .track()
                .is_some_and(|track| self.was_thrown_under(scene, track));
        }
        if thrown {
            self.rescan_from(scene, index, range);
            return true;
        }
        self.check_signal_passed(scene, index, before.flags.any(F::ELAPSED));
        self.check_passed_point(scene, index);
        false
    }

    /// A switch was thrown: what lies beyond it is forgotten, and searched for again (`tableRescanFrom`).
    fn rescan_from(&mut self, scene: &mut Scene<'_, '_>, index: usize, range: f64) {
        let switch = self.table.points[index].track();
        if let Some(switch) = switch {
            scene.tell(self.vehicle, Told::SwitchThrown(switch));
        }
        self.table.forget_watched_from(self.table.points[index].distance);
        let keep = self
            .table
            .points
            .iter()
            .rposition(|point| point.track() == switch)
            .map_or(index + 1, |at| at + 1);
        self.table.points.truncate(keep);
        for signal in [&mut self.table.next_signal, &mut self.table.next_stop_signal] {
            *signal = signal.filter(|signal| *signal < keep);
        }
        self.table.last_track = switch;
        self.trace_route(scene, range);
        self.table.sort();
    }

    /// What the train has gone past stops counting (`tableCheckPassedPoint`).
    fn check_passed_point(&mut self, scene: &Scene<'_, '_>, index: usize) {
        use PointFlags as F;
        let point = self.table.points[index];
        let powerless = self.powerless_at(scene, &point) != Running::Usual;
        let point_now = &mut self.table.points[index];
        match point.source {
            Some(Source::Track(track)) if !point.is_rails_end() => {
                let length = length_as_set(scene.around.network, track, point.route);
                if point.distance + length < -self.train.length {
                    point_now.flags = point.flags.without(F::ENABLED);
                } else if point.route == 0
                    && point.flags.any(F::ELAPSED)
                    && !point.flags.any(F::SWITCH)
                    && point.velocity < 0.0
                    && !powerless
                {
                    // under the train, neither a switch nor a crossing, and without a limit
                    point_now.drop_flags();
                }
            }
            Some(Source::Event(event)) if !point.flags.any(F::POINT_SPEED) => {
                // a car forgets a sign it is past, a plain one with a command of its own only once all of it is past it. Signals of trains are left to
                // the update, for they give commands
                let on_road = scene
                    .body(self.vehicle)
                    .is_some_and(|body| body.definition.category_flag() == 2);
                let reading = || scene.around.signs.read(event);
                let has_cell = || reading().is_none_or(|reading| reading.cell.is_some() || reading.of_road);
                if on_road
                    && point.distance < -0.75
                    && point.distance < if has_cell() { 0.0 } else { -self.train.length }
                {
                    point_now.flags = point.flags.without(F::ENABLED);
                }
            }
            _ => {}
        }
    }

    /// Tells of a signal the head has just passed (`CheckSignalPassed`).
    fn check_signal_passed(&mut self, scene: &mut Scene<'_, '_>, index: usize, was_behind: bool) {
        use PointFlags as F;
        let point = self.table.points[index];
        let is_behind = point.flags.any(F::ELAPSED);
        if !signal_passing::passed_now(was_behind, is_behind, point.seen_ahead) || !point.flags.any(F::EVENT)
        {
            return;
        }
        let Some(body) = scene.body(self.vehicle).filter(|body| body.definition.is_rail()) else {
            return;
        };
        let train_speed = body.speed();
        let Some(event) = point.event() else { return };
        let automatic_block = point.flags.any(F::AUTOMATIC_BLOCK_STOP);
        if point.flags.any(F::SIGNAL) && !automatic_block && point.velocity.abs() <= 0.0 {
            scene.tell(self.vehicle, Told::PassedAtDanger(event));
        }
        let Some(reading) = scene
            .around
            .signs
            .read(event)
            .filter(|reading| reading.cell.is_some())
        else {
            return;
        };
        let shunting = point.flags.any(F::SHUNT_SIGNAL);
        if !shunting && !point.flags.any(F::SIGNAL) {
            return;
        }
        // as the train came to it: its cell may already show stop, for this very train
        let speed = if automatic_block { 0.0 } else { point.velocity };
        let binds = !shunting || self.assignment.list.current().any(Orders::SHUNTING);
        let stops = speed.abs() < 0.5 && binds;
        scene.tell(
            self.vehicle,
            Told::SignalPassed(SignalPassed {
                event,
                speeds: [speed, reading.values[1]],
                train_speed,
                overrun: -point.distance,
                shunting,
                at_stop: stops && !automatic_block,
                automatic_block: stops && automatic_block,
            }),
        );
    }

    /// Nearer than the first of these a train stops at once, within the second it draws up \[m\]: at a stop for passengers, or at
    /// a signal and anything else (`train_proximity_margins`).
    pub(crate) fn train_margins(&self, scene: &Scene<'_, '_>, passenger_stop: bool) -> (f64, f64) {
        let vehicles = f64::from(self.train.vehicles);
        let (mut nearest, mut farthest) = if passenger_stop {
            // the numbers of the stop points were chosen for these
            let more = if self.train.cargo { 10.0 } else { 0.0 };
            (
                (5.0 + vehicles).clamp(10.0, 15.0) + more,
                (10.0 + vehicles).clamp(15.0, 40.0),
            )
        } else {
            // 8 to 15 m before a signal, however long the train is
            (8.0, 50.0)
        };
        if self.train.cargo {
            // their brakes are slower
            farthest += 10.0;
        }
        if scene.around.is_slippery() && self.train.vehicles > 1 {
            nearest += 5.0;
            farthest += 5.0;
        }
        if scene.body(self.vehicle).is_some_and(|body| body.speed() < 0.1) {
            // one which stopped too far off doesn't crawl a few metres on
            farthest = farthest.max(50.0);
        }
        (nearest, farthest)
    }
}

fn is_crossing(network: &Network, id: TrackId) -> bool {
    network
        .track(id)
        .is_some_and(|track| track.kind == TrackKind::Cross)
}

/// Both ends of the train, however it stands: for those who look for one of its vehicles.
pub(crate) fn are_ends(ends: &ByEnd<VehicleId>, one: VehicleId, other: VehicleId) -> bool {
    (ends[End::Front] == one && ends[End::Rear] == other)
        || (ends[End::Front] == other && ends[End::Rear] == one)
}
