// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/powerline_span.cpp, world/powerline_model.cpp (LampsClash),
// application/editormodepower.cpp (check_span)
//! Whether a power line is one which could stand: how high its conductors hang in the heat and under ice, with what force they bend the
//! poles, and whether the lamps of a pole run into each other. The original tells it in its editor, before a pole is put up; here it is told
//! of a scenery which was read.

use std::fmt;

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;

use super::catalog::{PowerCatalog, Strength};
use crate::catenary::powerline::{
    Arm, Conductor, Lamp, LampSpec, PoleSpec, PowerLines, catenary_parameter, ruling_span, span_curve,
    stress_at,
};
use crate::num::lerp;

/// The heat a conductor hangs the lowest in, and the cold it pulls the most in, degrees.
const WARMEST: f64 = 40.0;
const COLDEST: f64 = -25.0;
/// The temperature the ice is taken at, degrees.
const ICED: f64 = -5.0;
/// The least height over the ground where the catalogue has none, metres.
const LEAST_HEIGHT: f64 = 5.0;
/// The span is looked at in so many points.
const SAMPLES: usize = 65;
/// Nearer than that points are on one pole, metres.
const SHORTEST: f64 = 0.1;

/// The horizontal pull of a conductor at a stress, N.
pub fn tension_of(wire: &Conductor, stress: f64) -> f64 {
    stress * wire.loaded_area()
}

/// The least height of a span over a ground which runs straight from under its start to under its end; both are told against the start of the
/// span, so below it they are negative. None for a span which can't hang.
pub fn least_clearance(length: f64, rise: f64, parameter: f64, ground: [f64; 2]) -> Option<f64> {
    let curve = span_curve(length, rise, parameter, SAMPLES);
    let heights = curve
        .iter()
        .map(|point| point.up - lerp(ground[0], ground[1], point.along / length));
    heights.reduce(f64::min)
}

/// A state a conductor is checked in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireState {
    /// Degrees.
    pub temperature: f64,
    /// Its weight against that of the bare one: more with ice.
    pub load: f64,
}

/// The states for a temperature: bare, and under the usual ice at -5 degrees if the catalogue gives its load.
pub fn wire_states(wire: &Conductor, temperature: f64) -> Vec<WireState> {
    let bare = WireState {
        temperature,
        load: 1.0,
    };
    let iced = WireState {
        temperature: ICED,
        load: wire.reference_load,
    };
    let is_iced = wire.reference_load > 1.0;
    [bare].into_iter().chain(is_iced.then_some(iced)).collect()
}

/// The least height of a conductor over the ground in a state, in a span of a section which behaves as one of the length `ruling`.
pub fn clearance_in(
    wire: &Conductor,
    ruling: f64,
    state: WireState,
    length: f64,
    rise: f64,
    ground: [f64; 2],
) -> Option<f64> {
    let stress = stress_at(wire, ruling, state.temperature, state.load);
    least_clearance(length, rise, catenary_parameter(wire, stress, state.load), ground)
}

/// The most a conductor pulls with in a section, in its states for a temperature, N.
pub fn greatest_tension(wire: &Conductor, ruling: f64, temperature: f64) -> f64 {
    let states = wire_states(wire, temperature).into_iter();
    let pulls = states.map(|state| tension_of(wire, stress_at(wire, ruling, state.temperature, state.load)));
    pulls.fold(0.0, f64::max)
}

/// The pull of a conductor on a pole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    /// The level way to the span, along `x` and `z`, of length 1.
    pub toward: DVec2,
    /// N.
    pub tension: f64,
    /// Where it is fixed, metres over the ground.
    pub height: f64,
}

/// The force at a height which bends a pole as much as the pulls together, N.
pub fn equivalent_top_force(pulls: &[Pull], height: f64) -> f64 {
    if height <= 0.0 {
        return 0.0;
    }
    let moments = pulls
        .iter()
        .map(|pull| pull.toward * (pull.tension * pull.height));
    moments.sum::<DVec2>().length() / height
}

/// With what force a pole is bent, and what it bears that way, N.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs, reason = "told above")]
pub struct Bending {
    pub force: f64,
    pub bears: f64,
}

/// How pulls bend a pole which is turned by degrees about the upright. None where its strength isn't known.
pub fn bending_of(pulls: &[Pull], strength: &Strength, yaw: f64) -> Option<Bending> {
    if strength.height <= 0.0 || strength.along <= 0.0 || strength.across <= 0.0 {
        return None;
    }
    let sum: DVec2 = pulls
        .iter()
        .map(|pull| pull.toward * (pull.tension * pull.height / strength.height))
        .sum();
    if strength.round {
        return Some(Bending {
            force: sum.length(),
            bears: strength.along,
        });
    }
    // its `x` is along the line, `z` across
    let (sin, cos) = (math::sin(yaw.to_radians()), math::cos(yaw.to_radians()));
    let along = (sum.x * cos - sum.y * sin).abs();
    let across = (sum.x * sin + sum.y * cos).abs();
    let (force, bears) = if along / strength.along >= across / strength.across {
        (along, strength.along)
    } else {
        (across, strength.across)
    };
    Some(Bending { force, bears })
}

/// The least distance between two straight pieces (Ericson, Real-Time Collision Detection, 5.1.9).
fn distance([p1, q1]: [DVec3; 2], [p2, q2]: [DVec3; 2]) -> f64 {
    const TINY: f64 = 1e-12;
    let (d1, d2, r) = (q1 - p1, q2 - p2, p1 - p2);
    let (a, e, f) = (d1.length_squared(), d2.length_squared(), d2.dot(r));
    let (s, t) = if a <= TINY && e <= TINY {
        (0.0, 0.0)
    } else if a <= TINY {
        (0.0, (f / e).clamp(0.0, 1.0))
    } else if e <= TINY {
        ((-d1.dot(r) / a).clamp(0.0, 1.0), 0.0)
    } else {
        let (b, c) = (d1.dot(d2), d1.dot(r));
        let denominator = a * e - b * b;
        let s = if denominator > TINY {
            ((b * f - c * e) / denominator).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let t = (b * s + f) / e;
        if t < 0.0 {
            ((-c / a).clamp(0.0, 1.0), 0.0)
        } else if t > 1.0 {
            (((b - c) / a).clamp(0.0, 1.0), 1.0)
        } else {
            (s, t)
        }
    };
    (p1 + d1 * s).distance(p2 + d2 * t)
}

/// What a lamp takes up beside its pole: its arm as a tube, and its body as a rod as thick as it is wide or high.
struct Volume {
    tube: Vec<DVec3>,
    tube_radius: f64,
    body: [DVec3; 2],
    body_radius: f64,
}

impl Volume {
    fn of(arm: &Arm, lamp: &Lamp, spec: &LampSpec, foot: DVec3) -> Self {
        let heading = spec.heading.rem_euclid(360.0).round().to_radians();
        let out = DVec3::new(math::sin(heading), 0.0, math::cos(heading));
        let tube_radius = 0.5 * arm.tube;
        // the straight part on the head of a pole is shared by the arms of a double one
        let mut tube = arm_axis(arm, foot, out);
        tube.retain(|point| math::hypot(point.x, point.z) >= tube_radius);
        if tube.is_empty() {
            tube.push(foot);
        }
        let pitch = (arm.tilt + spec.tilt.map_or(lamp.tilt[0], f64::round)).to_radians();
        let along = out * math::cos(pitch) + DVec3::Y * math::sin(pitch);
        let up = along.cross(DVec3::Y.cross(out).normalize());
        let [length, width, height] = lamp.size;
        let from = tube[tube.len() - 1] - up * (0.5 * height);
        Self {
            tube,
            tube_radius,
            body: [from, from + along * length],
            body_radius: 0.5 * width.max(height),
        }
    }

    fn pieces(&self) -> impl Iterator<Item = [DVec3; 2]> + '_ {
        let single = (self.tube.len() == 1).then(|| [self.tube[0]; 2]);
        self.tube.windows(2).map(|two| [two[0], two[1]]).chain(single)
    }

    fn to_tube(&self, piece: [DVec3; 2]) -> f64 {
        self.pieces()
            .map(|own| distance(own, piece))
            .fold(f64::MAX, f64::min)
    }

    fn meets(&self, other: &Self) -> bool {
        let tubes = other
            .pieces()
            .map(|piece| self.to_tube(piece))
            .fold(f64::MAX, f64::min);
        tubes < self.tube_radius + other.tube_radius
            || distance(self.body, other.body) < self.body_radius + other.body_radius
            || self.to_tube(other.body) < self.tube_radius + other.body_radius
            || other.to_tube(self.body) < other.tube_radius + self.body_radius
    }
}

/// The axis of an arm from its foot: up the head, round the bend, and out at its tilt.
fn arm_axis(arm: &Arm, foot: DVec3, out: DVec3) -> Vec<DVec3> {
    const PIECES: u32 = 4;
    let (tilt, quarter) = (arm.tilt.to_radians(), std::f64::consts::FRAC_PI_2);
    let turn = quarter - tilt;
    let mut last = foot + DVec3::Y * arm.vertical;
    let mut points = vec![foot, last];
    for index in 1..=PIECES {
        let angle = quarter - turn * (f64::from(index) - 0.5) / f64::from(PIECES);
        let way = out * math::cos(angle) + DVec3::Y * math::sin(angle);
        last += way * (arm.bend * turn / f64::from(PIECES));
        points.push(last);
    }
    let rest = arm.reach - (last - foot).dot(out);
    if rest > 0.0 {
        points.push(last + (out + DVec3::Y * (math::sin(tilt) / math::cos(tilt))) * rest);
    }
    points
}

/// The first two lamps of a pole which run into each other. `feet` is where their arms stand, as the pole was made with.
pub fn lamps_clash(catalog: &PowerCatalog, pole: &PoleSpec, feet: &[DVec3]) -> Option<(usize, usize)> {
    if pole.lamps.len() != feet.len() {
        return None;
    }
    let catalog = &catalog.catalog;
    let volumes: Option<Vec<Volume>> = (pole.lamps.iter().zip(feet))
        .map(|(spec, foot)| {
            Some(Volume::of(
                catalog.arm(&spec.arm)?,
                catalog.lamp(&spec.lamp)?,
                spec,
                *foot,
            ))
        })
        .collect();
    let volumes = volumes?;
    let pairs =
        (0..volumes.len()).flat_map(|first| (first + 1..volumes.len()).map(move |second| (first, second)));
    pairs
        .into_iter()
        .find(|(first, second)| volumes[*first].meets(&volumes[*second]))
}

/// Something about a power line which couldn't stand so.
#[derive(Clone, Debug, PartialEq)]
pub enum Finding {
    /// A conductor hangs too low in the heat or under ice, or can't hang at all.
    Low {
        /// The line, by its number.
        line: usize,
        /// Its name.
        name: String,
        /// The span, from 0.
        span: usize,
        /// Metres over the ground. None: nothing can hang there.
        height: Option<f64>,
        /// The least it should have, metres.
        least: f64,
        /// It is so under ice, not in the heat.
        iced: bool,
    },
    /// A pole is bent with more than it bears.
    Bent {
        /// The pole, by its number.
        pole: usize,
        /// Its name.
        name: String,
        /// With what, N.
        bending: Bending,
    },
    /// Two lamps of a pole run into each other.
    Lamps {
        /// The pole, by its number.
        pole: usize,
        /// Its name.
        name: String,
        /// Their numbers on it.
        lamps: (usize, usize),
    },
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Low {
                name,
                span,
                height: Some(height),
                least,
                iced,
                ..
            } => {
                let when = if *iced {
                    "under the ice at -5 C"
                } else {
                    "at +40 C"
                };
                write!(
                    f,
                    "power line \"{name}\", span {span}: {when} the conductor hangs {height:.2} m over the ground, {least:.1} m is the least"
                )
            }
            Self::Low { name, span, .. } => {
                write!(
                    f,
                    "power line \"{name}\", span {span}: the conductor can't hang in this span"
                )
            }
            Self::Bent { name, bending, .. } => {
                let [force, bears] = [bending.force, bending.bears].map(|force| force / 1000.0);
                write!(
                    f,
                    "power pole \"{name}\" is bent with {force:.2} kN, it bears {bears:.2} kN"
                )
            }
            Self::Lamps { name, lamps, .. } => {
                write!(
                    f,
                    "power pole \"{name}\": the lamps {} and {} run into each other",
                    lamps.0, lamps.1
                )
            }
        }
    }
}

/// Looks at all lines and poles of a scenery. The ground under a span runs straight between the feet of its poles; a span with an end on no
/// pole is only looked at for the pull on the other one.
pub fn findings(lines: &PowerLines, catalog: &PowerCatalog) -> Vec<Finding> {
    let mut found = Vec::new();
    let mut names = std::collections::HashMap::new();
    for (index, pole) in lines.poles.iter().enumerate() {
        names.insert(pole.name().to_lowercase(), index);
    }
    let least = catalog.catalog.clearance("ground_lv").unwrap_or(LEAST_HEIGHT);
    let mut pulls: Vec<Vec<Pull>> = vec![Vec::new(); lines.poles.len()];
    for (index, line) in lines.lines.iter().enumerate() {
        let (wire, points) = (&line.what.wire, &line.what.points);
        let level = |span: usize| {
            let way = points[span + 1].at - points[span].at;
            DVec2::new(way.x, way.z)
        };
        let count = points.len().saturating_sub(1);
        let mut first = 0;
        while first < count {
            let last = (first + 1..count)
                .find(|point| points[*point].anchor)
                .unwrap_or(count);
            let lengths = (first..last).map(|span| level(span).length());
            let lengths: Vec<f64> = lengths.filter(|length| *length >= SHORTEST).collect();
            let section = first..last;
            first = last;
            let Some(ruling) = ruling_span(&lengths) else {
                continue;
            };
            let tension = greatest_tension(wire, ruling, COLDEST);
            for span in section {
                let (way, length) = (level(span), level(span).length());
                if length < SHORTEST {
                    continue;
                }
                let ends = [span, span + 1].map(|point| {
                    let pole = names.get(&points[point].pole.to_lowercase()).copied();
                    pole.filter(|_| !points[point].pole.is_empty())
                });
                for ((pole, point), toward) in ends.into_iter().zip([span, span + 1]).zip([way, -way]) {
                    if let Some(pole) = pole {
                        pulls[pole].push(Pull {
                            toward: toward / length,
                            tension,
                            height: points[point].at.y - lines.poles[pole].what.at.y,
                        });
                    }
                }
                let [Some(from), Some(to)] = ends else { continue };
                let start = points[span].at.y;
                let ground = [from, to].map(|pole| lines.poles[pole].what.at.y - start);
                let rise = points[span + 1].at.y - start;
                let low = wire_states(wire, WARMEST).into_iter().find_map(|state| {
                    let height = clearance_in(wire, ruling, state, length, rise, ground);
                    height
                        .is_none_or(|height| height < least)
                        .then_some((height, state.load > 1.0))
                });
                if let Some((height, iced)) = low {
                    found.push(Finding::Low {
                        line: index,
                        name: line.name().to_owned(),
                        span,
                        height,
                        least,
                        iced,
                    });
                }
            }
        }
    }
    for (index, (pole, pulls)) in lines.poles.iter().zip(&pulls).enumerate() {
        let strength = catalog.strength(&pole.what);
        let bent = strength.and_then(|strength| bending_of(pulls, &strength, pole.what.yaw));
        if let Some(bending) = bent.filter(|bent| bent.force > bent.bears) {
            found.push(Finding::Bent {
                pole: index,
                name: pole.name().to_owned(),
                bending,
            });
        }
        let feet = lines.shapes[index].map_or(&[][..], |shape| &lines.models[shape][0].feet);
        if let Some(lamps) = lamps_clash(catalog, &pole.what, feet) {
            found.push(Finding::Lamps {
                pole: index,
                name: pole.name().to_owned(),
                lamps,
            });
        }
    }
    found
}
