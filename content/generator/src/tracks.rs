// SPDX-License-Identifier: MPL-2.0
//! The tracks: how they lie, the pieces they are cut into, and what the pieces tell the game.

use crate::line::Line;
use crate::math::{V3, cos, num, nums, sin, v};
use std::fmt::Write;

/// The radius of the diverging track of all turnouts.
const TURNOUT_RADIUS: f64 = 300.0;
/// Its angle has the tangent 1/9; the arc tangent, written out because it never changes.
const TURNOUT_ANGLE: f64 = 0.110_657_221_173_895_65;
/// The distance between tracks beside each other.
pub const SPACING: f64 = 5.0;

/// The length of a turnout along its straight track.
pub fn turnout_length() -> f64 {
    // twice the tangent of the arc
    2.0 * TURNOUT_RADIUS * sin(TURNOUT_ANGLE) / (1.0 + cos(TURNOUT_ANGLE))
}

/// The way along the line from the points of a turnout to where the track beside it is parallel.
pub fn crossover_length() -> f64 {
    let (side, ahead) = arc_end();
    2.0 * ahead + (SPACING - 2.0 * side) * cos(TURNOUT_ANGLE) / sin(TURNOUT_ANGLE)
}

/// How far aside and ahead the diverging track of a turnout ends.
fn arc_end() -> (f64, f64) {
    (
        TURNOUT_RADIUS * (1.0 - cos(TURNOUT_ANGLE)),
        TURNOUT_RADIUS * sin(TURNOUT_ANGLE),
    )
}

/// A curve from `from` to `to`; the handles are relative to the ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    pub from: V3,
    pub to: V3,
    pub handles: Option<(V3, V3)>,
    pub roll: (f64, f64),
    pub radius: f64,
}

/// What a track is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Switch,
    Road,
}

/// A piece of track or road.
#[derive(Clone, Debug)]
pub struct Track {
    pub name: String,
    pub kind: Kind,
    pub width: f64,
    pub paths: Vec<Path>,
    /// `flat`, `tunnel`, `canyon`, `bank`: what the sounds and the wind go by.
    pub surroundings: &'static str,
    /// Two textures with their measures.
    pub look: String,
    /// Keys and values at the end.
    pub extras: Vec<(String, String)>,
}

impl Track {
    /// The statement of the scenery.
    pub fn text(&self) -> String {
        let mut out = format!(
            "node -1 0 {} track {} {} {} 0.15 25 20 0 {} vis\n{}\n",
            self.name,
            match self.kind {
                Kind::Plain => "normal",
                Kind::Switch => "switch",
                Kind::Road => "road",
            },
            num(self.paths.first().map_or(0.0, |p| (p.to - p.from).length()), 2),
            num(self.width, 3),
            self.surroundings,
            self.look,
        );
        for p in &self.paths {
            let (a, b) = p.handles.unwrap_or_default();
            let _ = writeln!(
                out,
                "{} {}\n{}\n{}\n{} {}\n{}",
                nums(p.from, 4),
                num(p.roll.0, 3),
                nums(a, 4),
                nums(b, 4),
                nums(p.to, 4),
                num(p.roll.1, 3),
                num(p.radius, 1),
            );
        }
        for (key, value) in &self.extras {
            let _ = writeln!(out, "{key} {value}");
        }
        out + "endtrack\n"
    }
}

/// Rails and ballast.
const RAILS: &str = "testowo/szyna 2.4 testowo/podsypka 0.35 0.75 0.6";
/// The same with the texture whose sleepers are left out, for turnouts.
const RAILS_SWITCH: &str = "testowo/szyna 2.4 testowo/podsypka_zwr 0.35 0.75 0.6";

/// An event which a train sets off, or sees from afar, at a place of a track.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    /// The number of the track.
    pub track: u8,
    pub s: f64,
    /// Whether for trains which go towards station B.
    pub ahead: bool,
    pub event: &'static str,
}

/// A part of a track on which the presence of a train is known.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub track: u8,
    pub from: f64,
    pub to: f64,
    pub name: &'static str,
}

/// A turnout: the points and the way they lie.
#[derive(Clone, Copy, Debug)]
pub struct Turnout {
    pub name: &'static str,
    /// The number of the track it lies in, and of the one it leads to.
    pub from: u8,
    pub to: u8,
    pub s: f64,
    /// Whether trains towards station B come upon the points first.
    pub facing: bool,
    pub section: &'static str,
}

/// How far to the right of track 1 a track lies.
pub fn offset(track: u8) -> f64 {
    match track {
        // station A has its other tracks on the left, station B on the right
        2 => -SPACING,
        3 => -2.0 * SPACING,
        12 => SPACING,
        13 => 2.0 * SPACING,
        _ => 0.0,
    }
}

/// All turnouts.
pub const TURNOUTS: [Turnout; 6] = [
    Turnout {
        name: "te_a_zwr1",
        from: 1,
        to: 2,
        s: 100.0,
        facing: true,
        section: "te_a_iz1",
    },
    Turnout {
        name: "te_a_zwr2",
        from: 1,
        to: 2,
        s: 700.0,
        facing: false,
        section: "te_a_iz2",
    },
    Turnout {
        name: "te_a_zwr3",
        from: 2,
        to: 3,
        s: 200.0,
        facing: true,
        section: "te_a_it2",
    },
    Turnout {
        name: "te_b_zwr1",
        from: 1,
        to: 12,
        s: 3100.0,
        facing: true,
        section: "te_b_iz1",
    },
    Turnout {
        name: "te_b_zwr2",
        from: 1,
        to: 12,
        s: 3700.0,
        facing: false,
        section: "te_b_iz2",
    },
    Turnout {
        name: "te_b_zwr3",
        from: 12,
        to: 13,
        s: 3600.0,
        facing: false,
        section: "te_b_it2",
    },
];

/// Where the sidings end.
pub const SIDING_END: [(u8, f64); 2] = [(3, 470.0), (13, 3330.0)];

/// The pieces of all railway tracks.
pub fn railway(line: &Line, marks: &[Mark], sections: &[Section], named: &[(u8, f64)]) -> Vec<Track> {
    let mut out = Vec::new();
    let (straight, whole) = (turnout_length(), crossover_length());
    for t in &TURNOUTS {
        let sign = if t.facing { 1.0 } else { -1.0 };
        let base = offset(t.from);
        let side = (offset(t.to) - base).signum();
        let place = |ahead: f64, aside: f64| line.beside(t.s + sign * ahead, base + side * aside, 0.0);
        let (aside, ahead) = arc_end();
        // the handles of the arc: a third of the turn would do, this is the length for a circle
        let handle = 4.0 / 3.0 * sin(TURNOUT_ANGLE / 4.0) / cos(TURNOUT_ANGLE / 4.0) * TURNOUT_RADIUS;
        let here = line.at(t.s);
        let forward = here.ahead * sign;
        let across = here.right * side;
        let slanted = forward * cos(TURNOUT_ANGLE) + across * sin(TURNOUT_ANGLE);
        let start = place(0.0, 0.0);
        let track = |name: String, kind, paths, section: &str, look: &str| Track {
            name,
            kind,
            width: 1.435,
            paths,
            surroundings: "flat",
            look: look.into(),
            extras: vec![
                ("velocity".into(), "40".into()),
                ("isolated".into(), section.into()),
            ],
        };
        let mut switch = track(
            t.name.into(),
            Kind::Switch,
            vec![
                Path {
                    from: start,
                    to: place(straight, 0.0),
                    handles: None,
                    roll: (0.0, 0.0),
                    radius: 0.0,
                },
                Path {
                    from: start,
                    to: place(ahead, aside),
                    handles: Some((forward * handle, slanted * -handle)),
                    roll: (0.0, 0.0),
                    radius: TURNOUT_RADIUS,
                },
            ],
            t.section,
            RAILS_SWITCH,
        );
        // only the diverging track is slow
        switch.extras[0].1 = "-40".into();
        out.push(switch);
        // straight on, slanted, and back to parallel
        let middle = whole - ahead;
        out.push(track(
            format!("{}_a", t.name),
            Kind::Plain,
            vec![Path {
                from: place(ahead, aside),
                to: place(middle, SPACING - aside),
                handles: None,
                roll: (0.0, 0.0),
                radius: 0.0,
            }],
            t.section,
            RAILS,
        ));
        out.push(track(
            format!("{}_b", t.name),
            Kind::Plain,
            vec![Path {
                from: place(middle, SPACING - aside),
                to: place(whole, SPACING),
                handles: Some((slanted * handle, forward * -handle)),
                roll: (0.0, 0.0),
                radius: TURNOUT_RADIUS,
            }],
            t.section,
            RAILS,
        ));
    }
    for track in [1, 2, 3, 12, 13] {
        plain(line, track, marks, sections, named, &mut out);
    }
    out
}

/// The places along a track where there is neither a turnout nor the way out of one.
fn free_stretches(track: u8) -> Vec<(f64, f64)> {
    let (straight, whole) = (turnout_length(), crossover_length());
    let mut ends: Vec<(f64, f64)> = Vec::new();
    // taken stretches
    let mut taken: Vec<(f64, f64)> = Vec::new();
    for t in &TURNOUTS {
        let sign = if t.facing { 1.0 } else { -1.0 };
        if t.from == track {
            let other = t.s + sign * straight;
            taken.push((t.s.min(other), t.s.max(other)));
        }
        if t.to == track {
            ends.push((t.s + sign * whole, sign));
        }
    }
    let (mut from, mut to) = match track {
        1 => (0.0, crate::line::LENGTH),
        _ => (f64::INFINITY, f64::NEG_INFINITY),
    };
    for (s, sign) in ends {
        if sign > 0.0 {
            from = from.min(s)
        } else {
            to = to.max(s)
        }
    }
    for (siding, end) in SIDING_END {
        if siding == track {
            if from.is_finite() { to = end } else { from = end }
        }
    }
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::new();
    for (a, b) in taken {
        out.push((from, a));
        from = b;
    }
    out.push((from, to));
    out
}

fn plain(
    line: &Line,
    track: u8,
    marks: &[Mark],
    sections: &[Section],
    named: &[(u8, f64)],
    out: &mut Vec<Track>,
) {
    for (from, to) in free_stretches(track) {
        let mut cuts = vec![from, to];
        let own = marks.iter().filter(|m| m.track == track).map(|m| m.s);
        let sections_here = sections.iter().filter(|s| s.track == track);
        let named_here = named.iter().filter(|n| n.0 == track).map(|n| n.1);
        cuts.extend(
            own.chain(sections_here.flat_map(|s| [s.from, s.to]))
                .chain(named_here)
                .chain(Line::marks())
                .filter(|s| *s > from + 1.0 && *s < to - 1.0),
        );
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        for w in cuts.windows(2) {
            let bent = !Line::straight(w[0], w[1]);
            let longest = if bent { 36.0 } else { 185.0 };
            let n = ((w[1] - w[0]) / longest).ceil().max(1.0) as usize;
            for i in 0..n {
                let step = (w[1] - w[0]) / n as f64;
                let a = w[0] + step * i as f64;
                let b = if i + 1 == n { w[1] } else { a + step };
                out.push(piece(line, track, (a, b), bent, marks, sections));
            }
        }
    }
}

/// The name of the piece of a track which begins at a place.
pub fn piece_name(track: u8, s: f64) -> String {
    let (station, number) = if track > 10 {
        ("b", track - 10)
    } else {
        ("a", track)
    };
    if track == 1 {
        format!("te_t1_{:04}", s.round() as i64)
    } else {
        format!("te_{station}_t{number}_{:04}", s.round() as i64)
    }
}

fn piece(
    line: &Line,
    track: u8,
    (a, b): (f64, f64),
    bent: bool,
    marks: &[Mark],
    sections: &[Section],
) -> Track {
    let (p, q) = (line.at(a), line.at(b));
    let r = offset(track);
    let turn = (q.heading - p.heading).abs();
    let near = |s: f64, t: f64| (s - t).abs() < 0.6;
    let mut extras = Vec::new();
    for m in marks.iter().filter(|m| m.track == track) {
        if m.ahead && near(m.s, b) {
            extras.push(("event2".into(), m.event.into()));
        } else if !m.ahead && near(m.s, a) {
            extras.push(("event1".into(), m.event.into()));
        }
    }
    let middle = (a + b) * 0.5;
    let limit = if track == 1 { Line::limit(middle) } else { 40.0 };
    extras.push(("velocity".into(), num(limit, 0)));
    if let Some(s) = sections
        .iter()
        .find(|s| s.track == track && s.from < middle && s.to > middle)
    {
        extras.push(("isolated".into(), s.name.into()));
    }
    Track {
        name: piece_name(track, a),
        kind: Kind::Plain,
        width: 1.435,
        paths: vec![Path {
            from: p.beside(r, 0.0),
            to: q.beside(r, 0.0),
            handles: bent.then(|| {
                let third = (b - a) / 3.0;
                (p.along() * third, q.along() * -third)
            }),
            roll: (p.roll, q.roll),
            radius: if turn > 1e-9 { (b - a) / turn } else { 0.0 },
        }],
        surroundings: if crate::terrain::in_tunnel(middle) {
            "tunnel"
        } else if (1960.0..2300.0).contains(&middle) {
            "canyon"
        } else {
            "flat"
        },
        look: RAILS.into(),
        extras,
    }
}

/// A road across the line or beside it, through points at the height of its surface.
pub fn road(name: &str, points: &[V3], width: f64, velocity: f64, events: [&str; 2]) -> Vec<Track> {
    let n = points.len();
    let direction = |i: usize| {
        let (a, b) = (points[i.saturating_sub(1)], points[(i + 1).min(n - 1)]);
        (b - a).unit()
    };
    (1..n)
        .map(|i| {
            let (a, b) = (points[i - 1], points[i]);
            let third = (b - a).length() / 3.0;
            let mut extras = Vec::new();
            if i == 1 && !events[0].is_empty() {
                extras.push(("event2".into(), events[0].into()));
            }
            if i == n - 1 && !events[1].is_empty() {
                extras.push(("event1".into(), events[1].into()));
            }
            extras.push(("velocity".into(), num(velocity, 0)));
            Track {
                name: format!("{name}_{i:02}"),
                kind: Kind::Road,
                width,
                paths: vec![Path {
                    from: a,
                    to: b,
                    handles: Some((direction(i - 1) * third, direction(i) * -third)),
                    roll: (0.0, 0.0),
                    radius: 60.0,
                }],
                surroundings: "flat",
                look: "testowo/asfalt 6 testowo/pobocze 0.12 0.8 0.5".into(),
                extras,
            }
        })
        .collect()
}

/// The point of a path at a share of its way, as the game draws it.
pub fn along(path: &Path, t: f64) -> V3 {
    let (a, b) = path.handles.unwrap_or_else(|| {
        let third = (path.to - path.from) * (1.0 / 3.0);
        (third, -third)
    });
    let u = 1.0 - t;
    path.from * (u * u * u)
        + (path.from + a) * (3.0 * u * u * t)
        + (path.to + b) * (3.0 * u * t * t)
        + path.to * (t * t * t)
}

/// A level direction, from the angle a model is placed with.
pub fn facing(degrees: f64) -> V3 {
    let a = crate::math::rad(degrees);
    v(sin(a), 0.0, cos(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Track> {
        railway(&Line::new(), &[], &[], &[])
    }

    #[test]
    fn turnouts_have_the_angle_one_in_nine() {
        assert!((sin(TURNOUT_ANGLE) / cos(TURNOUT_ANGLE) - 1.0 / 9.0).abs() < 1e-15);
        assert!((turnout_length() - 33.231).abs() < 1e-3);
    }

    #[test]
    fn every_end_meets_another_or_is_a_stub() {
        let tracks = all();
        let ends: Vec<(V3, V3)> = tracks
            .iter()
            .flat_map(|t| {
                t.paths.iter().enumerate().flat_map(|(i, p)| {
                    let near = |t: f64| (along(p, t) - along(p, if t > 0.5 { 0.999 } else { 0.001 })).unit();
                    // the points of a turnout count once
                    let first = (i == 0).then(|| (p.from, near(0.0)));
                    first.into_iter().chain([(p.to, near(1.0))])
                })
            })
            .collect();
        let mut stubs = 0;
        for (i, (p, way)) in ends.iter().enumerate() {
            let met: Vec<&(V3, V3)> = ends
                .iter()
                .enumerate()
                .filter(|(j, q)| *j != i && (q.0 - *p).length() < 1e-3)
                .map(|(_, q)| q)
                .collect();
            match met[..] {
                [] => stubs += 1,
                // and they go on in the same direction
                [q] => assert!(way.dot(q.1) < -0.99999, "a kink at {p:?}"),
                _ => panic!("more than two ends at {p:?}"),
            }
        }
        // both ends of track 1 and the ends of the two sidings
        assert_eq!(stubs, 4);
    }

    #[test]
    fn pieces_follow_the_line() {
        let line = Line::new();
        for t in all().iter().filter(|t| t.name.starts_with("te_t1_")) {
            let p = &t.paths[0];
            let from: f64 = t.name[6..].parse().unwrap();
            let length = (p.to - p.from).length();
            let middle = line.at(from + length * 0.5).at;
            assert!((along(p, 0.5) - middle).length() < 0.55, "{}", t.name);
            // the sideways error alone, as the names are rounded to metres
            let side = (along(p, 0.5) - middle).dot(line.at(from + length * 0.5).right);
            assert!(side.abs() < 0.02, "{}: {side}", t.name);
        }
    }

    #[test]
    fn turnouts_never_touch() {
        let tracks = all();
        let switches: Vec<_> = tracks.iter().filter(|t| t.kind == Kind::Switch).collect();
        for (i, a) in switches.iter().enumerate() {
            for b in &switches[i + 1..] {
                for p in &a.paths {
                    for q in &b.paths {
                        assert!((p.from - q.from).length() > 1.0);
                        assert!((p.to - q.to).length() > 1.0);
                        assert!((p.to - q.from).length() > 1.0);
                    }
                }
            }
        }
    }

    #[test]
    fn marks_become_events_of_the_right_end() {
        let marks = [
            Mark {
                track: 1,
                s: 1500.0,
                ahead: true,
                event: "there",
            },
            Mark {
                track: 1,
                s: 1500.0,
                ahead: false,
                event: "back",
            },
        ];
        let tracks = railway(&Line::new(), &marks, &[], &[]);
        let with = |key: &str| {
            tracks
                .iter()
                .find(|t| t.extras.iter().any(|e| e.0 == key))
                .unwrap()
        };
        let place = Line::new().at(1500.0).at;
        assert!((with("event2").paths[0].to - place).length() < 1e-9);
        assert!((with("event1").paths[0].from - place).length() < 1e-9);
    }
}
