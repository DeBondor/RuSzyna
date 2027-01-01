// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! Portals of their legs and beam, and how what hangs under a beam is turned with it.

use std::f64::consts::PI;

use rsz_core::glam::{DMat4, DVec3};
use rsz_core::math::{atan2, cos, sin};

use super::super::cantilever::{Beam, Catalogue, Mast, Placed};
use super::super::entry::Gantry;
use super::super::scene::Catenary;
use super::{Fitted, ScenePart, Stock};

/// So little askew a drop hangs in the plane of its bracket, degrees; more, and it is square to the beam.
const ASKEW: f64 = 2.0;

/// The bottom of the beam at its ends: each on the mount of its leg.
fn beam_ends(gantry: &Gantry, first: &Mast, second: Option<&Mast>, span: f64) -> [DVec3; 2] {
    let [a, b] = gantry.points;
    let run = (b - a).with_y(0.0);
    let inward = run * (1.0 / run.length().max(1e-6));
    if first.semi > 0.0 {
        // half a portal: its beam goes from the face of the leg, or both ways
        let height = DVec3::Y * first.mounts[0];
        let reach = inward * (first.offset + first.semi);
        let near = if first.both { -reach } else { inward * first.offset };
        return [a + height + near, a + height + reach];
    }
    let level = usize::from(gantry.high);
    let from = a + inward * first.offset + DVec3::Y * first.mounts[level];
    let to = match second {
        Some(second) => b - inward * second.offset + DVec3::Y * second.mounts[level],
        None => from + inward * span,
    };
    [from, to]
}

/// The beam of a portal and the bottom of it at its ends. None when the catalogue lacks a part of it.
pub(super) fn beam_line<'a>(catalogue: &'a Catalogue, gantry: &Gantry) -> Option<(&'a Beam, [DVec3; 2])> {
    let first = catalogue.masts.get(&gantry.masts[0])?;
    let second = match gantry.masts[1].as_str() {
        "" => None,
        name => Some(catalogue.masts.get(name)?),
    };
    let beam = catalogue.beams.get(&gantry.beam)?;
    Some((beam, beam_ends(gantry, first, second, beam.span)))
}

/// A leg: X of its model goes along the beam, turned by what its type says.
fn leg(mast: &Mast, along: f64, height: f64) -> Placed {
    let extra = mast.turn * PI / 180.0;
    let (c, s) = (cos(extra), sin(extra));
    let mut placed = Placed::new("leg", "", [0.0, along, height]);
    placed.model.clone_from(&mast.model);
    placed.rotation = [-s, -c, 0.0, c, -s, 0.0, 0.0, 0.0, 1.0];
    placed
}

fn lying(beam: &Beam, pitch: f64) -> Placed {
    let (c, s) = (cos(pitch), sin(pitch));
    let turned = [0.0, -1.0, 0.0, c, 0.0, -s, s, 0.0, c];
    let angle = beam.turn * PI / 180.0;
    let (tc, ts) = (cos(angle), sin(angle));
    let spin = [tc, -ts, 0.0, ts, tc, 0.0, 0.0, 0.0, 1.0];
    let mut placed = Placed::new("beam", "", [0.0; 3]);
    placed.model.clone_from(&beam.model);
    placed.rotation = std::array::from_fn(|cell| {
        let (row, column) = (cell / 3, cell % 3);
        (0..3).map(|k| turned[row * 3 + k] * spin[k * 3 + column]).sum()
    });
    placed
}

impl Catenary {
    /// An earlier portal puts the leg two of them share.
    fn has_earlier_leg(&self, index: usize, at: DVec3) -> bool {
        self.gantries[..index].iter().any(|(_, other)| {
            (other.points.iter().zip(&other.masts))
                .any(|(point, mast)| !mast.is_empty() && (*point - at).with_y(0.0).length_squared() < 0.0025)
        })
    }

    /// A portal of the models of its legs and its beam. None when the catalogue hasn't got them, or they don't go together.
    pub fn fitted_gantry(&self, index: usize) -> Option<Fitted> {
        let catalogue = self.shown_stock()?.catalogue();
        let gantry = &self.gantries.get(index)?.1;
        let (beam, mut ends) = beam_line(catalogue, gantry)?;
        let single = gantry.masts[1].is_empty();
        let [a, b] = gantry.points;
        let run = (b - a).with_y(0.0);
        let distance = run.length();
        if single != beam.single || distance < if single { 0.1 } else { 1.0 } {
            return None;
        }
        let mut fitted = Fitted {
            pole: true,
            ..Fitted::default()
        };
        let mut put = |placed: &Placed, origin: DVec3, toward: DVec3| {
            if placed.model.is_empty() {
                return;
            }
            fitted.parts.push(ScenePart {
                model: placed.model.clone(),
                skin: gantry.skin.clone(),
                at: DMat4::from_translation(origin) * placed.in_scenery(atan2(toward.x, toward.z)),
            });
        };
        for (number, (name, at)) in gantry.masts.iter().zip(gantry.points).enumerate() {
            let Some(mast) = catalogue.masts.get(name) else {
                continue;
            };
            if !self.has_earlier_leg(index, at) {
                put(
                    &leg(mast, if number == 0 { 0.0 } else { distance }, at.y - a.y),
                    a,
                    run,
                );
            }
        }
        if gantry.reversed && !single {
            ends.swap(0, 1);
        }
        let run = ends[1] - ends[0];
        let level = run.with_y(0.0);
        put(&lying(beam, atan2(run.y, level.length())), ends[0], level);
        Some(fitted)
    }
}

/// How the beam a bracket hangs under lies against its plane, degrees. 0 for one which hangs under none.
fn beam_turn(line: &Catenary, stock: &Stock, index: usize, heading: f64) -> f64 {
    let found = stock
        .portal_of(index)
        .and_then(|number| beam_line(&stock.catalogue, &line.gantries[number].1));
    let Some((_, [from, to])) = found else { return 0.0 };
    let run = (to - from).with_y(0.0).normalize_or_zero();
    let (s, c) = (sin(heading), cos(heading));
    let (mut x, mut y) = (-run.x * c + run.z * s, run.x * s + run.z * c);
    if y < 0.0 {
        (x, y) = (-x, -y);
    }
    atan2(-x, y) * 180.0 / PI
}

/// How a drop is turned from the plane of its bracket, degrees.
pub(super) fn drop_turn(line: &Catenary, stock: &Stock, index: usize, heading: f64) -> f64 {
    let turn = beam_turn(line, stock, index, heading);
    if turn.abs() > ASKEW { turn } else { 0.0 }
}
