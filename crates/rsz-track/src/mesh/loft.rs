// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Segment.cpp
//! Profiles drawn along a path.

use rsz_core::TrackId;
use rsz_core::glam::{DVec3, Vec2, Vec3};
use rsz_scenery::{Name, TrackKind};

use super::{Part, Piece, Vertex, profile};
use crate::network::Network;
use crate::num::{clamp, cos32, sin32, wrap32};
use crate::segment::{Segment, drawn_across};
use crate::uneven::{Amounts, UP_PER_MM, bed_share};

/// The part of a path a profile goes along.
#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    /// The second half of the profile is the one at the end.
    pub transition: bool,
    /// Metres of the track one length of the texture covers.
    pub length: f32,
    /// How many intervals are left out at the start.
    pub skip: usize,
    /// The interval it goes up to. 0: to the end of the path.
    pub end: usize,
    /// How far it is moved to the left at both ends of the part, metres.
    pub aside: [f32; 2],
}

impl Span {
    pub fn new(transition: bool, length: f32) -> Self {
        Self {
            transition,
            length,
            skip: 0,
            end: 0,
            aside: [0.0; 2],
        }
    }
}

/// A place along the path as it is drawn.
#[derive(Clone, Copy)]
struct Station {
    point: Vec3,
    /// The unit vector across.
    across: Vec3,
    distance: f64,
    /// The share of the profile of the end.
    share: f32,
    v: f32,
}

/// Draws profiles along a path of a track.
pub(super) struct Loft<'a> {
    network: &'a Network,
    index: usize,
    path: usize,
    segment: &'a Segment,
    origin: DVec3,
    /// The height of the rail over the ballast.
    rail: f32,
    /// The cant the profiles are made at, if it isn't that of the ends of the path.
    baked: Option<f32>,
    uneven: bool,
    settles: bool,
}

impl<'a> Loft<'a> {
    pub fn new(network: &'a Network, index: usize, path: usize, rail: f32, origin: DVec3) -> Self {
        let track = &network.tracks[index];
        Self {
            network,
            index,
            path,
            segment: track.path(path as u8),
            origin,
            rail,
            baked: (track.kind == TrackKind::Switch).then(|| profile::rolls(track)[0]),
            uneven: track.is_uneven(),
            settles: track.is_uneven() || network.live[index].buckle.is_some(),
        }
    }

    pub fn piece(&self, part: Part, texture: Option<&Name>, shape: &[Vertex], span: &Span) -> Piece {
        Piece {
            part,
            texture: texture.cloned(),
            vertices: self.run(shape, span, None),
            strip: if span.transition {
                shape.len()
            } else {
                shape.len() * 2
            },
        }
    }

    fn station(&self, interval: usize, t: f64, reach: f64) -> (Vec3, Vec3) {
        let end = match interval {
            0 => self.segment.joint(0),
            last if last == self.segment.intervals() => self.segment.joint(1),
            _ => None,
        };
        if let Some((place, across)) = end {
            return ((place - self.origin).as_vec3(), across.as_vec3());
        }
        self.free_station(t, reach)
    }

    fn free_station(&self, t: f64, reach: f64) -> (Vec3, Vec3) {
        let chord = self.segment.end(1) - self.segment.end(0);
        let across = drawn_across(self.segment.direction(t, reach), chord);
        ((self.segment.point(t) - self.origin).as_vec3(), across)
    }

    /// Draws a profile along a part of the path, in strips of twice its points for each interval. `edge` gets the places of its
    /// first point.
    pub fn run(&self, shape: &[Vertex], span: &Span, mut edge: Option<&mut Vec<Vec3>>) -> Vec<Vertex> {
        let intervals = self.segment.intervals();
        let last = if span.end == 0 {
            intervals
        } else {
            span.end.min(intervals)
        };
        let half = if span.transition {
            shape.len() / 2
        } else {
            shape.len()
        };
        let (from, to) = if span.transition {
            shape.split_at(half)
        } else {
            (shape, shape)
        };
        let mut vertices = Vec::with_capacity(2 * half * last.saturating_sub(span.skip));
        let length = self.segment.length();
        // the first 10 cm
        let reach = f64::from((0.1 / length) as f32);
        let knot = |interval: usize| f64::from(self.segment.knot(interval) as f32);
        let mut step = self.segment.step() as f32;
        let mut s = (self.segment.step() * span.skip as f64) as f32;
        let end = (length * last as f64 / intervals as f64) as f32;
        let parts = last as f32 - span.skip as f32;
        let (point, across) = self.station(span.skip, knot(span.skip), reach);
        let mut one = Station {
            point,
            across,
            distance: 0.0,
            share: 0.0,
            v: 1.0,
        };
        for interval in span.skip + 1..=last {
            s += step;
            let mut share = (interval - span.skip) as f32 / parts;
            if interval == last {
                step -= s - end;
                s = end;
                share = 1.0;
            }
            one.v = wrap32(one.v, 1.0);
            one.distance = f64::from(s - step);
            let (point, across) = self.station(interval, knot(interval), reach);
            let two = Station {
                point,
                across,
                distance: f64::from(s),
                share,
                v: one.v - step / span.length,
            };
            if let (Some(edge), Some(from), Some(to)) = (&mut edge, from.first(), to.first()) {
                edge.push(self.place(from, to, &one, span.aside).0);
                if interval == intervals {
                    edge.push(self.place(from, to, &two, span.aside).0);
                }
            }
            for (from, to) in from.iter().zip(to) {
                vertices.push(self.vertex(from, to, &one, span.aside));
                vertices.push(self.vertex(from, to, &two, span.aside));
            }
            one = two;
        }
        vertices
    }

    /// Draws a profile with another one at its end along the whole path, in a number of equal intervals.
    pub fn steps(&self, shape: &[Vertex], texture_length: f32, steps: usize) -> Vec<Vertex> {
        let length = self.segment.length();
        let (from, to) = shape.split_at(shape.len() / 2);
        let step = (length / steps as f64) as f32;
        let mut vertices = Vec::with_capacity(shape.len() * steps);
        let station = |k: usize, v: f32| {
            let t = match k {
                0 => 0.0,
                last if last == steps => 1.0,
                _ => self.segment.parameter(length * k as f64 / steps as f64),
            };
            let joint = match k {
                0 => self.segment.joint(0),
                last if last == steps => self.segment.joint(1),
                _ => None,
            };
            let (point, across) = match joint {
                Some((place, across)) => ((place - self.origin).as_vec3(), across.as_vec3()),
                None => self.free_station(t, 0.1 / length),
            };
            let share = k as f32 / steps as f32;
            Station {
                point,
                across,
                distance: f64::from(share) * length,
                share,
                v,
            }
        };
        let mut one = station(0, 1.0);
        for k in 1..=steps {
            one.v = wrap32(one.v, 1.0);
            let two = station(k, one.v - step / texture_length);
            for (from, to) in from.iter().zip(to) {
                vertices.push(self.vertex(from, to, &one, [0.0; 2]));
                vertices.push(self.vertex(from, to, &two, [0.0; 2]));
            }
            one = two;
        }
        vertices
    }

    /// The place and the normal of a point of a profile, before the cant and the unevenness.
    fn place(&self, from: &Vertex, to: &Vertex, at: &Station, aside: [f32; 2]) -> (Vec3, Vec3) {
        let (near, far) = (1.0 - at.share, at.share);
        let across = near * (from.position.x - aside[0]) + far * (to.position.x - aside[1]);
        let mut point = at.across * across + at.point;
        let mut normal;
        if std::ptr::eq(from, to) {
            // the same profile all along: as it is, without what the mixing would round off
            point.y += from.position.y;
            normal = from.normal.x * at.across;
            normal.y += from.normal.y;
        } else {
            point.y += near * from.position.y + far * to.position.y;
            normal = (near * from.normal.x + far * to.normal.x) * at.across;
            normal.y += near * from.normal.y + far * to.normal.y;
        }
        (point, normal)
    }

    fn vertex(&self, from: &Vertex, to: &Vertex, at: &Station, aside: [f32; 2]) -> Vertex {
        let (position, normal) = self.place(from, to, at, aside);
        let u = if std::ptr::eq(from, to) {
            from.uv.x
        } else {
            (1.0 - at.share) * from.uv.x + at.share * to.uv.x
        };
        let mut vertex = Vertex {
            position,
            normal: normal.normalize_or_zero(),
            uv: Vec2::new(u, at.v),
        };
        self.roll(&mut vertex, at);
        self.settle(&mut vertex, at);
        vertex
    }

    /// Turns a vertex from the cant its profile was made at to that of the path there.
    fn roll(&self, vertex: &mut Vertex, at: &Station) {
        let Some(baked) = self.baked else { return };
        let delta = self
            .segment
            .roll_at(clamp(at.distance, 0.0, self.segment.length()))
            - baked;
        if delta.abs() < 1e-6 {
            return;
        }
        let (sin, cos) = (sin32(delta), cos32(delta));
        let turn = |vector: Vec3| {
            let across = vector.dot(at.across);
            let along = vector - at.across * across - Vec3::new(0.0, vector.y, 0.0);
            let up = Vec3::new(0.0, -across * sin + vector.y * cos, 0.0);
            along + at.across * (across * cos + vector.y * sin) + up
        };
        vertex.position = at.point + turn(vertex.position - at.point);
        vertex.normal = turn(vertex.normal);
    }

    /// Moves a vertex with the uneven or buckled track. The foot of the ballast stays.
    fn settle(&self, vertex: &mut Vertex, at: &Station) {
        if !self.settles {
            return;
        }
        let track = &self.network.tracks[self.index];
        let gauge = track.width.abs().max(0.1);
        // the rails settle apart about the middle of the track, and what is outside them goes with the rail
        let aside = clamp(
            (vertex.position - at.point).dot(at.across),
            -0.5 * gauge,
            0.5 * gauge,
        );
        let depth = f64::from(at.point.y - vertex.position.y);
        let share = bed_share(depth, f64::from(self.rail), f64::from(track.bed_height()));
        if share <= 0.0 {
            return;
        }
        let amount = if self.uneven {
            self.network
                .uneven_at(TrackId::from(self.index), self.path as u8, at.distance)
        } else {
            Amounts::default()
        };
        let across = at.across.as_dvec3();
        let level = self
            .network
            .field()
            .level(self.origin + at.point.as_dvec3(), across);
        vertex.position.y -=
            (share * UP_PER_MM * amount.cross * level * f64::from(aside) / f64::from(gauge)) as f32;
        let point = self.origin + vertex.position.as_dvec3();
        let stray = self.network.stray(self.index, point, amount, at.distance, across);
        vertex.position += (share * stray).as_vec3();
    }
}
