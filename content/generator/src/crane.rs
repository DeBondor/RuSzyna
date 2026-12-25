// SPDX-License-Identifier: MPL-2.0
//! The crane of the goods yard: the one model with bones, in the format EU07M (`.ng3d`, see `docs/eu07m-format.md` of MaSzyna). One mesh
//! bends by two bones: the column turns by a channel, the jib goes up and down by a clip.

use std::f64::consts::PI;

use crate::math::{V3, cos, rad, sin, smooth, v};
use crate::mesh::Part;
use crate::palette::{cell, paint};
use crate::trackside::THINGS;

/// The clip which lifts something: up, a while there, down again.
pub const CLIP: &str = "Podnoszenie";
/// How long it is, seconds.
pub const CLIP_LENGTH: f64 = 14.0;
/// The channel which turns the column, 0 to [`MOST_TURN`] degrees to the right.
pub const CHANNEL: &str = "Obrot";
pub const MOST_TURN: f64 = 90.0;
/// How far the clip lifts the jib, degrees.
const LIFT: f64 = 50.0;
/// The axis of the jib.
const HINGE: V3 = v(0.0, 0.35, 3.1);
/// It is seen from so far, metres.
const RANGE: f32 = 1200.0;

/// The axes of the text models as the game has them.
fn turned(p: V3) -> [f32; 3] {
    [-p.x as f32, p.z as f32, p.y as f32]
}

/// Numbers one after another, as they lie in the file.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn whole(mut self, numbers: &[u32]) -> Self {
        self.0.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        self
    }

    fn real(mut self, numbers: &[f32]) -> Self {
        self.0.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        self
    }

    fn short(mut self, numbers: &[u16]) -> Self {
        self.0.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        self
    }

    fn plain(mut self, bytes: &[u8]) -> Self {
        self.0.extend(bytes);
        self
    }
}

/// A section which is a table of records of the same size.
fn table(records: &[Bytes]) -> Bytes {
    let size = records.first().map_or(0, |record| record.0.len());
    let head = Bytes::default().whole(&[records.len() as u32, size as u32]);
    records.iter().fold(head, |all, record| all.plain(&record.0))
}

/// A number from -1 to 1 in 16 bits.
fn share(x: f64) -> u16 {
    ((x.clamp(-1.0, 1.0) * 32767.0).round() as i16) as u16
}

/// The turn which takes the axes `x`, `y` and `z` to a frame of a corner, as x, y, z and w above 0.
fn turn_of(normal: V3) -> [f64; 4] {
    let aside = if normal.y.abs() < 0.9 {
        v(0.0, 1.0, 0.0)
    } else {
        v(1.0, 0.0, 0.0)
    };
    let x = aside.cross(normal).unit();
    let y = normal.cross(x);
    let z = normal;
    let trace = x.x + y.y + z.z;
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [(y.z - z.y) / s, (z.x - x.z) / s, (x.y - y.x) / s, s * 0.25]
    } else if x.x > y.y && x.x > z.z {
        let s = (1.0 + x.x - y.y - z.z).sqrt() * 2.0;
        [s * 0.25, (y.x + x.y) / s, (z.x + x.z) / s, (y.z - z.y) / s]
    } else if y.y > z.z {
        let s = (1.0 + y.y - x.x - z.z).sqrt() * 2.0;
        [(y.x + x.y) / s, s * 0.25, (z.y + y.z) / s, (z.x - x.z) / s]
    } else {
        let s = (1.0 + z.z - x.x - y.y).sqrt() * 2.0;
        [(z.x + x.z) / s, (z.y + y.z) / s, s * 0.25, (x.y - y.x) / s]
    };
    let sign = if q[3] < 0.0 { -1.0 } else { 1.0 };
    let q = q.map(|part| part * sign);
    // the sign of w says which way the picture goes, so it may not be 0
    [q[0], q[1], q[2], q[3].max(1.0 / 32767.0)]
}

/// The turn about the axis across the jib which lifts it by some degrees, packed: the three smaller numbers, then which is the largest.
fn lifted(degrees: f64) -> Bytes {
    let half = rad(degrees) * 0.5;
    let parts = [-sin(half), 0.0, 0.0].map(|part| share(part * std::f64::consts::SQRT_2));
    debug_assert!(cos(half) > sin(half));
    Bytes::default().short(&parts).short(&[3])
}

/// What turns with the column, and the jib with its hook. All in the axes of the text models, the jib level and forward.
fn shapes() -> [Part; 2] {
    let mut column = Part::new("kolumna", THINGS);
    column.bar(
        v(0.0, 0.0, -0.6),
        v(0.0, 0.0, 0.25),
        (0.9, 0.9),
        16,
        paint(cell::CONCRETE),
    );
    column.bar(
        v(0.0, 0.0, 0.25),
        v(0.0, 0.0, 3.3),
        (0.3, 0.22),
        12,
        paint(cell::YELLOW),
    );
    column.block(v(-0.45, -1.25, 2.2), v(0.45, -0.2, 3.0), paint(cell::DARK_GREY));
    let mut jib = Part::new("wysiegnik", THINGS);
    let at = |i: usize| v(0.0, -0.1 + 0.4 * i as f64, HINGE.z);
    let thick = |i: usize| 0.2 - 0.006 * i as f64;
    for i in 0..17 {
        let colour = if i % 4 < 2 { cell::YELLOW } else { cell::BLACK };
        jib.bar(at(i), at(i + 1), (thick(i), thick(i + 1)), 8, paint(colour));
    }
    let end = at(17);
    jib.bar(end, end - v(0.0, 0.0, 1.1), (0.05, 0.05), 6, paint(cell::BLACK));
    let hook = end - v(0.0, 0.0, 1.1);
    jib.block(
        hook - v(0.14, 0.14, 0.35),
        hook + v(0.14, 0.14, 0.0),
        paint(cell::RED),
    );
    [column, jib]
}

/// How much of a corner of the jib goes with it, in 255ths: around the hinge it bends.
fn with_jib(p: V3) -> u8 {
    (smooth(-0.1, 1.1, p.y) * 255.0).round() as u8
}

/// The file.
pub fn model() -> Vec<u8> {
    let mut names = vec![String::new()];
    let mut name = |text: &str| {
        names.push(text.into());
        names.len() as u32 - 1
    };
    let [mesh, column, jib] = ["zuraw", "kolumna", "wysiegnik"].map(&mut name);
    let [clip, channel, material] = [CLIP, CHANNEL, THINGS].map(&mut name);

    let (mut places, mut looks, mut weights) = (Bytes::default(), Bytes::default(), Bytes::default());
    let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
    let mut count = 0_u32;
    for (bone, part) in shapes().iter().enumerate() {
        for tri in &part.triangles {
            let [a, b, c] = tri.corners.map(|corner| corner.at);
            let flat = (b - a).cross(c - a).unit();
            for corner in tri.corners {
                let place = turned(corner.at);
                for axis in 0..3 {
                    low[axis] = low[axis].min(place[axis]);
                    high[axis] = high[axis].max(place[axis]);
                }
                let normal = v(-flat.x, flat.z, flat.y);
                let uv = corner.uv.map(|part| part as f32);
                places = places.real(&place);
                looks = looks.short(&turn_of(normal).map(share)).real(&uv);
                let up = if bone == 0 { 0 } else { with_jib(corner.at) };
                weights = weights.plain(&[0, 1, 0, 0, 255 - up, up, 0, 0]);
                count += 1;
            }
        }
    }

    // name, the one above, end of what is below, flags; shift, turn, scale; mesh, components, the range squared, a number of old files
    let node = |name: u32, parent: i32, end: u32, flags: u32, at: V3, mesh: i32, components: [u32; 2]| {
        Bytes::default()
            .whole(&[name, parent as u32, end, flags])
            .real(&turned(at))
            .real(&[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0])
            .whole(&[mesh as u32, components[0], components[1]])
            .real(&[0.0, RANGE * RANGE])
            .whole(&[0])
    };
    const MOVES: u32 = 1;
    let nodes = [
        node(mesh, -1, 1, 0, V3::default(), 0, [0, 0]),
        node(column, -1, 3, MOVES, V3::default(), -1, [0, 1]),
        node(jib, 1, 3, MOVES, HINGE, -1, [0, 0]),
    ];
    let middle: [f32; 3] = std::array::from_fn(|axis| (low[axis] + high[axis]) * 0.5);
    let reach = (0..3)
        .map(|axis| (high[axis] - middle[axis]).powi(2))
        .sum::<f32>()
        .sqrt();
    let ball = [middle[0], middle[1], middle[2], reach];
    // triangles without indices, drawn in the pass of solid things
    let primitive = Bytes::default()
        .whole(&[0, count, 0, count, 0, 0, 0, 4 | 0x40])
        .real(&ball);
    let look = Bytes::default()
        .whole(&[material, 0, 0])
        .real(&[-1.0])
        .real(&[1.0; 8])
        .real(&[0.08, 0.08, 0.08, 1.0, 0.0, 0.0, 0.0, 1.0]);
    // each bone from the frame of the model to its own: only shifted back
    let bone = |node: u32, at: V3| {
        let unit = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        Bytes::default()
            .whole(&[node, 0, 0, 0])
            .real(&unit)
            .real(&turned(at * -1.0))
    };

    // the joint of the column: a hinge about the upright axis, limited
    let turn = rad(MOST_TURN) as f32;
    let joint = Bytes::default()
        .plain(&[1, 1, 0, 0])
        .whole(&[0])
        .real(&[0.0, 1.0, 0.0, -turn, 0.0, 0.0, 0.0]);
    // the channel in degrees, and what it moves: the first component. To the right is backwards about the axis
    let channel = Bytes::default()
        .whole(&[channel])
        .real(&[0.0, MOST_TURN as f32, 0.0])
        .short(&[1, 0])
        .whole(&[0, 0])
        .real(&[(-PI / 180.0) as f32, 0.0]);
    let component = |kind: &[u8; 4], to: u8, target: u32, from: usize, size: usize| {
        Bytes::default()
            .plain(kind)
            .short(&[1])
            .plain(&[to, 0])
            .whole(&[target, from as u32, size as u32])
    };
    let components = [
        component(b"JOIN", 1, 1, 0, joint.0.len()),
        component(b"CHNL", 0, 0, joint.0.len(), channel.0.len()),
    ];

    let mut text = Bytes::default();
    let mut ends = Bytes::default().whole(&[0]);
    for name in &names {
        text = text.plain(name.as_bytes());
        ends = ends.whole(&[text.0.len() as u32]);
    }
    let strings = Bytes::default()
        .whole(&[names.len() as u32, text.0.len() as u32])
        .plain(&ends.0)
        .plain(&text.0);

    let times = [0.0, 4.0, 10.0, CLIP_LENGTH as f32];
    let turns = [0.0, LIFT, LIFT, 0.0].map(lifted);
    let sections = [
        (b"STRS", true, strings),
        (b"NODE", true, table(&nodes)),
        (b"MESH", true, table(&[Bytes::default().whole(&[0, 1, 0, 0])])),
        (b"PRIM", true, table(&[primitive])),
        (b"MATL", true, table(&[look])),
        (b"SKIN", false, table(&[Bytes::default().whole(&[0, 2, 1, 0])])),
        (b"SKJT", false, table(&[bone(1, V3::default()), bone(2, HINGE)])),
        (b"CMPT", false, table(&components)),
        (b"CDAT", false, joint.plain(&channel.0)),
        (
            b"ACLP",
            false,
            table(&[Bytes::default()
                .whole(&[clip, 0, 0, 1])
                .real(&[CLIP_LENGTH as f32, 0.0, 0.0, 0.0])]),
        ),
        // the turns of the jib, straight from one to the next
        (
            b"ATRK",
            false,
            table(&[Bytes::default()
                .whole(&[2])
                .plain(&[1, 1, 0, 0])
                .whole(&[4, 0, 0, 0])]),
        ),
        (b"ATIM", false, Bytes::default().real(&times)),
        (
            b"AROT",
            false,
            turns
                .into_iter()
                .fold(Bytes::default(), |all, turn| all.plain(&turn.0)),
        ),
        (b"VPOS", true, places),
        (b"VATT", true, looks),
        (b"VSKN", false, weights),
    ];
    file(&sections)
}

/// Puts the sections behind the head and the list of them.
fn file(sections: &[(&[u8; 4], bool, Bytes)]) -> Vec<u8> {
    const HEAD: usize = 64;
    const ENTRY: usize = 32;
    let mut list = Vec::new();
    let mut data = Vec::new();
    let start = HEAD + ENTRY * sections.len();
    for (name, required, section) in sections {
        while !(start + data.len()).is_multiple_of(64) {
            data.push(0);
        }
        list.extend(*name);
        list.extend(u32::from(*required).to_le_bytes());
        for number in [start + data.len(), section.0.len(), section.0.len()] {
            list.extend((number as u64).to_le_bytes());
        }
        data.extend(&section.0);
    }
    let hash = list
        .iter()
        .chain(&data)
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    let mut out = b"EU7M".to_vec();
    out.extend([1, 0, 0, 0]);
    out.extend([0, sections.len() as u32].iter().flat_map(|n| n.to_le_bytes()));
    let size = (start + data.len()) as u64;
    for number in [HEAD as u64, size, hash, 0, 0, 0] {
        out.extend(number.to_le_bytes());
    }
    out.extend(list);
    out.extend(data);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_point_along_their_normals() {
        for normal in [
            v(0.0, 1.0, 0.0),
            v(0.0, -1.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(0.0, 0.0, -1.0),
            v(0.3, -0.5, 0.8).unit(),
        ] {
            let [x, y, z, w] = turn_of(normal);
            // the third axis turned
            let found = v(
                2.0 * (x * z + w * y),
                2.0 * (y * z - w * x),
                1.0 - 2.0 * (x * x + y * y),
            );
            assert!((found - normal).length() < 1e-3, "{normal:?} {found:?}");
        }
    }
}
