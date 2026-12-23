// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Traction.cpp
//! The overhead wire as lines.

use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::Traction;

/// The most droppers of a span.
const MOST: u32 = 1000;

/// The lines of a span of the overhead wire, against an origin: the contact wires, the messenger sagging between its ends, the
/// second messenger of four wires, and the droppers. A span with a [type](Traction::line_type) has these too: the original
/// works out its wires from the tables of the types, which isn't done here.
pub fn wire_lines(span: &Traction, origin: DVec3) -> Vec<[Vec3; 2]> {
    let local = |point: DVec3| (point - origin).as_vec3();
    let [start, end] = span.contact;
    let run = end - start;
    let plan = (run.x * run.x + run.z * run.z).sqrt();
    let offset = if span.wires == 2 {
        0.0
    } else {
        f64::from(span.wire_offset)
    };
    // to the side of the first contact wire
    let aside = if plan > 0.0 {
        DVec3::new(run.z / plan, 0.0, -run.x / plan) * offset
    } else {
        DVec3::ZERO
    };
    let mut lines = vec![[local(start - aside), local(end - aside)]];
    let parts = span.sections.min(MOST);
    let step = f64::from(if parts > 0 { 1.0 / parts as f32 } else { 0.0 });
    let [carrier, carrier_end] = span.messenger;
    let last = parts.saturating_sub(1);
    // the points of the messenger over the droppers, and those of the contact wires under them
    let hung: Vec<(u32, DVec3, DVec3)> = (0..last)
        .map(|index| {
            let share = step * f64::from(index + 1);
            let sag = (1.0 - (share - 0.5).abs() * 2.0).max(0.0) as f32;
            let mut point = carrier + (carrier_end - carrier) * share;
            point.y -= f64::from(sag.sqrt()) * span.sag;
            (index, point, start + run * share)
        })
        .collect();
    let at_end = |index: u32| index == 0 || index + 1 == last;
    let four = span.wires == 4;
    let down = |point: DVec3, by: f64| point - DVec3::new(0.0, by, 0.0);
    let mut along = |points: Vec<DVec3>| {
        lines.extend(points.windows(2).map(|two| [local(two[0]), local(two[1])]));
    };
    if span.wires > 1 {
        // of four wires the other messenger hangs at the ends
        let shown = hung
            .iter()
            .filter(|(index, ..)| span.wires < 4 || !at_end(*index));
        let points = shown.map(|(_, point, _)| *point);
        along([carrier].into_iter().chain(points).chain([carrier_end]).collect());
    }
    if span.wires > 2 {
        along(vec![start + aside, end + aside]);
    }
    if four {
        let points = hung
            .iter()
            .map(|(index, point, _)| down(*point, if at_end(*index) { 0.25 * span.sag } else { 0.05 }));
        let ends = [carrier, carrier_end].map(|point| down(point, 0.65 * span.sag));
        along([ends[0]].into_iter().chain(points).chain([ends[1]]).collect());
    }
    if span.wires > 1 {
        for (index, top, bottom) in hung {
            let lower = match four {
                true if at_end(index) => 0.25 * span.sag,
                true => 0.05,
                false => 0.0,
            };
            // to the one wire and to the other in turn
            let bottom = if index % 2 == 0 {
                bottom - aside
            } else {
                bottom + aside
            };
            lines.push([local(down(top, lower)), local(bottom)]);
            if four && (index == 1 || index + 2 == last) {
                lines.push([local(down(top, 0.05)), local(top)]);
            }
        }
    }
    lines
}
