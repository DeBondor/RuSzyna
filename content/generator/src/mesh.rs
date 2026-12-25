// SPDX-License-Identifier: MPL-2.0
//! Models: parts made of triangles, and the `.t3d` text they are written as.
//!
//! A model is built with `x` to the right, `y` forward and `z` up, in metres, as the format wants it. Triangles go
//! counterclockwise seen from outside. A placed model looks along `+z` of the scenery at the angle 0, its right side to `-x`.

use crate::math::{V3, cos, num, nums, sin, v};
use std::f64::consts::TAU;
use std::fmt::Write;

/// How a face takes its picture from the texture of its part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    /// One colour of a palette (see [`crate::palette`]), by the number of its cell.
    Cell(u8),
    /// The whole texture again and again, this many metres each time.
    Tile(f64),
    /// A piece of the texture, once: left, bottom, right and top, from 0 to 1.
    Piece([f64; 4]),
}

/// Cells in a row of a palette, and how much of the side of the texture the palette takes.
pub const CELLS: f64 = 8.0;
pub const PALETTE_SHARE: f64 = 0.5;

/// A corner of a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub at: V3,
    pub uv: [f64; 2],
}

/// A triangle. Those which share a bit of `smooth` are shaded as one round surface; 0 is flat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tri {
    pub corners: [Vertex; 3],
    pub smooth: u32,
}

/// Where a moving part has its pivot, and which way its own axes point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pivot {
    pub x: V3,
    pub y: V3,
    pub z: V3,
    pub at: V3,
}

impl Pivot {
    /// The axes of the model, at a place.
    pub fn at(at: V3) -> Self {
        Self {
            x: v(1.0, 0.0, 0.0),
            y: v(0.0, 1.0, 0.0),
            z: v(0.0, 0.0, 1.0),
            at,
        }
    }

    /// `y` and `z` are given, `x` follows.
    pub fn facing(at: V3, y: V3, z: V3) -> Self {
        let y = y.unit();
        let x = y.cross(z).unit();
        Self {
            x,
            y,
            z: x.cross(y),
            at,
        }
    }

    /// A point of the model as the part sees it.
    pub fn inside(&self, p: V3) -> V3 {
        let d = p - self.at;
        v(d.dot(self.x), d.dot(self.y), d.dot(self.z))
    }

    /// A point of the part as the model sees it.
    pub fn outside(&self, p: V3) -> V3 {
        self.at + self.x * p.x + self.y * p.y + self.z * p.z
    }
}

/// What a submodel is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Mesh,
    /// A light: its colour, how far it shines in metres, and the angles of the whole cone and of its bright middle.
    Spot {
        colour: [u8; 3],
        reach: f64,
        cone: f64,
        core: f64,
    },
}

/// A submodel.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub parent: Option<String>,
    pub kind: Kind,
    /// Whether the game moves it. Its vertices are then in the axes of its pivot.
    pub animated: bool,
    pub pivot: Option<Pivot>,
    pub texture: String,
    pub glass: bool,
    /// Glows by itself.
    pub shines: bool,
    /// A screen a script draws on: it glows whatever the light is, and shows its picture from 0 to 1.
    pub screen: bool,
    /// Not drawn from further than this; 0 is no limit.
    pub range: f64,
    pub triangles: Vec<Tri>,
}

impl Part {
    /// A part which stands still.
    pub fn new(name: &str, texture: &str) -> Self {
        Self {
            name: name.into(),
            parent: None,
            kind: Kind::Mesh,
            animated: false,
            pivot: None,
            texture: texture.into(),
            glass: false,
            shines: false,
            screen: false,
            range: 0.0,
            triangles: Vec::new(),
        }
    }

    /// A part the game moves around or along the axes of its pivot. It is still built in the coordinates of the model.
    pub fn moving(name: &str, texture: &str, pivot: Pivot) -> Self {
        Self {
            animated: true,
            pivot: Some(pivot),
            ..Self::new(name, texture)
        }
    }

    pub fn child_of(mut self, parent: &str) -> Self {
        self.parent = Some(parent.into());
        self
    }

    pub fn glass(mut self) -> Self {
        self.glass = true;
        self
    }

    pub fn shining(mut self) -> Self {
        self.shines = true;
        self
    }

    pub fn within(mut self, range: f64) -> Self {
        self.range = range;
        self
    }

    fn push(&mut self, points: [V3; 3], uvs: [[f64; 2]; 3], smooth: u32) {
        // a triangle without an area has no normal and shows nothing
        if (points[1] - points[0]).cross(points[2] - points[0]).length() < 1e-9 {
            return;
        }
        self.triangles.push(Tri {
            corners: std::array::from_fn(|i| Vertex {
                at: points[i],
                uv: uvs[i],
            }),
            smooth,
        });
    }

    /// A triangle.
    pub fn tri(&mut self, points: [V3; 3], paint: Paint) {
        let uv = spread(&points, paint);
        self.push(points, [uv[0], uv[1], uv[2]], 0);
    }

    /// Four corners: with [`Paint::Piece`] the first is the lower left one of the picture and the second the lower right one.
    pub fn quad(&mut self, points: [V3; 4], paint: Paint) {
        self.quad_smooth(points, paint, 0);
    }

    fn quad_smooth(&mut self, p: [V3; 4], paint: Paint, smooth: u32) {
        let uv = spread(&p, paint);
        self.push([p[0], p[1], p[2]], [uv[0], uv[1], uv[2]], smooth);
        self.push([p[0], p[2], p[3]], [uv[0], uv[2], uv[3]], smooth);
    }

    /// The round middle of a quad, up to its sides, with that of its picture.
    pub fn disc(&mut self, p: [V3; 4], sides: usize, paint: Paint) {
        let uv = spread(&p, paint);
        let rim = |i: usize| {
            let t = TAU * (i % sides) as f64 / sides as f64;
            let (x, y) = ((1.0 + cos(t)) * 0.5, (1.0 + sin(t)) * 0.5);
            let at = p[0] + (p[1] - p[0]) * x + (p[3] - p[0]) * y;
            let on =
                |axis: usize| uv[0][axis] + (uv[1][axis] - uv[0][axis]) * x + (uv[3][axis] - uv[0][axis]) * y;
            (at, [on(0), on(1)])
        };
        for i in 1..sides - 1 {
            let (a, b, c) = (rim(0), rim(i), rim(i + 1));
            self.push([a.0, b.0, c.0], [a.1, b.1, c.1], 0);
        }
    }

    /// The same quad seen from both sides.
    pub fn sheet(&mut self, p: [V3; 4], paint: Paint) {
        self.quad(p, paint);
        let paint = match paint {
            Paint::Piece([l, b, r, t]) => Paint::Piece([r, b, l, t]),
            other => other,
        };
        self.quad([p[1], p[0], p[3], p[2]], paint);
    }

    /// A box with all its sides.
    pub fn block(&mut self, min: V3, max: V3, paint: Paint) {
        self.sides(min, max, "lrbftd", paint);
    }

    /// Some sides of a box: `l`eft, `r`ight, `b`ack, `f`ront, `t`op, `d`own.
    pub fn sides(&mut self, a: V3, b: V3, which: &str, paint: Paint) {
        let p = |x: bool, y: bool, z: bool| {
            v(
                if x { b.x } else { a.x },
                if y { b.y } else { a.y },
                if z { b.z } else { a.z },
            )
        };
        for side in which.chars() {
            let corners = match side {
                'l' => [
                    p(false, true, false),
                    p(false, false, false),
                    p(false, false, true),
                    p(false, true, true),
                ],
                'r' => [
                    p(true, false, false),
                    p(true, true, false),
                    p(true, true, true),
                    p(true, false, true),
                ],
                'b' => [
                    p(false, false, false),
                    p(true, false, false),
                    p(true, false, true),
                    p(false, false, true),
                ],
                'f' => [
                    p(true, true, false),
                    p(false, true, false),
                    p(false, true, true),
                    p(true, true, true),
                ],
                't' => [
                    p(false, false, true),
                    p(true, false, true),
                    p(true, true, true),
                    p(false, true, true),
                ],
                _ => [
                    p(false, true, false),
                    p(true, true, false),
                    p(true, false, false),
                    p(false, false, false),
                ],
            };
            self.quad(corners, paint);
        }
    }

    /// A round bar or cone from `a` to `b`, with flat ends where it has a radius. A thin one is seen from afar: nobody counts its sides, nor sees
    /// its ends.
    pub fn bar(&mut self, a: V3, b: V3, radius: (f64, f64), sides: usize, paint: Paint) {
        let is_thin = radius.0.max(radius.1) < 0.045;
        let sides = if is_thin { sides.min(4) } else { sides };
        self.rod(a, b, radius, sides, !is_thin, paint);
    }

    /// The same for what one sits before, a knob or a button: round and closed however thin it is.
    pub fn knob(&mut self, a: V3, b: V3, radius: (f64, f64), sides: usize, paint: Paint) {
        self.rod(a, b, radius, sides.min(8), true, paint);
    }

    fn rod(&mut self, a: V3, b: V3, radius: (f64, f64), sides: usize, has_ends: bool, paint: Paint) {
        let axis = (b - a).unit();
        let aside = if axis.z.abs() < 0.9 {
            v(0.0, 0.0, 1.0)
        } else {
            v(1.0, 0.0, 0.0)
        };
        let e1 = axis.cross(aside).unit();
        let e2 = axis.cross(e1);
        let rim = |c: V3, r: f64, i: usize| {
            let t = TAU * (i % sides) as f64 / sides as f64;
            c + (e1 * cos(t) + e2 * sin(t)) * r
        };
        for i in 0..sides {
            self.quad_smooth(
                [
                    rim(a, radius.0, i),
                    rim(a, radius.0, i + 1),
                    rim(b, radius.1, i + 1),
                    rim(b, radius.1, i),
                ],
                paint,
                1,
            );
        }
        for (c, r, back) in [(a, radius.0, true), (b, radius.1, false)] {
            if !has_ends || r < 1e-6 {
                continue;
            }
            for i in 1..sides - 1 {
                let (p, q) = (rim(c, r, i), rim(c, r, i + 1));
                let (p, q) = if back { (q, p) } else { (p, q) };
                self.tri([rim(c, r, 0), p, q], paint);
            }
        }
    }

    /// A body turned on a lathe. Its axis starts at `from` and goes along the unit vector `axis`; the profile has the way
    /// along the axis, the radius, and the paint of the band from there to the next point.
    pub fn lathe(&mut self, from: V3, axis: V3, profile: &[(f64, f64, Paint)], sides: usize) {
        let aside = if axis.z.abs() < 0.9 {
            v(0.0, 0.0, 1.0)
        } else {
            v(1.0, 0.0, 0.0)
        };
        let e1 = axis.cross(aside).unit();
        let e2 = axis.cross(e1);
        let at = |(along, r, _): (f64, f64, Paint), i: usize| {
            let t = TAU * (i % sides) as f64 / sides as f64;
            from + axis * along + (e1 * cos(t) + e2 * sin(t)) * r
        };
        for w in profile.windows(2) {
            let (p, q) = (w[0], w[1]);
            for i in 0..sides {
                let paint = p.2;
                if p.1 <= 0.0 {
                    self.tri([at(p, 0), at(q, i + 1), at(q, i)], paint);
                } else if q.1 <= 0.0 {
                    self.tri([at(p, i), at(p, i + 1), at(q, 0)], paint);
                } else {
                    self.quad([at(p, i), at(p, i + 1), at(q, i + 1), at(q, i)], paint);
                }
            }
        }
    }

    /// A flat outline, counterclockwise seen from the front and without hollows, pushed back by `depth` along `back`.
    pub fn slab(&mut self, outline: &[V3], back: V3, face: Paint, rim: Paint) {
        for i in 1..outline.len().saturating_sub(1) {
            self.tri([outline[0], outline[i], outline[i + 1]], face);
            self.tri(
                [outline[0] + back, outline[i + 1] + back, outline[i] + back],
                face,
            );
        }
        for i in 0..outline.len() {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            self.quad([b, a, a + back, b + back], rim);
        }
    }

    /// A wall with openings. `corner` is its lower left corner seen from the side it is painted on; `openings` are given as
    /// left, bottom, right, top along `across` and `up`. `bands` are the heights where another colour begins, from the bottom.
    pub fn wall(&mut self, w: &Wall) {
        let (width, height) = (w.across.length(), w.up.length());
        let (ex, ey) = (w.across.unit(), w.up.unit());
        let mut xs = vec![0.0, width];
        let mut ys = vec![0.0, height];
        for o in w.openings {
            xs.extend([o[0].clamp(0.0, width), o[2].clamp(0.0, width)]);
            ys.extend([o[1].clamp(0.0, height), o[3].clamp(0.0, height)]);
        }
        ys.extend(w.bands.iter().map(|b| b.0.clamp(0.0, height)));
        for list in [&mut xs, &mut ys] {
            list.sort_by(f64::total_cmp);
            list.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        }
        let open = |x: f64, y: f64| {
            w.openings
                .iter()
                .any(|o| x > o[0] && x < o[2] && y > o[1] && y < o[3])
        };
        for y in ys.windows(2) {
            let my = (y[0] + y[1]) * 0.5;
            let paint = w
                .bands
                .iter()
                .rev()
                .find(|b| b.0 <= my)
                .or(w.bands.first())
                .map_or(Paint::Tile(1.0), |b| b.1);
            let mut from: Option<f64> = None;
            for (i, x) in xs.iter().enumerate() {
                let solid = xs.get(i + 1).is_some_and(|n| !open((x + n) * 0.5, my));
                match (from, solid) {
                    (None, true) => from = Some(*x),
                    (Some(f), false) => {
                        let at = |x: f64, y: f64| w.corner + ex * x + ey * y;
                        self.quad([at(f, y[0]), at(*x, y[0]), at(*x, y[1]), at(f, y[1])], paint);
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        if w.reveal > 0.0 {
            // the sides of the openings, going into the wall
            let inward = ey.cross(ex) * w.reveal;
            for o in w.openings {
                let at = |x: f64, y: f64| w.corner + ex * x + ey * y;
                let c = [at(o[0], o[1]), at(o[2], o[1]), at(o[2], o[3]), at(o[0], o[3])];
                for i in 0..4 {
                    let (a, b) = (c[i], c[(i + 1) % 4]);
                    self.quad([a, b, b + inward, a + inward], w.frame);
                }
            }
        }
    }

    /// Everything of another part, moved and turned: what is at the origin of `pivot` goes to its place.
    pub fn add_moved(&mut self, other: &Part, pivot: &Pivot) {
        self.triangles.extend(other.triangles.iter().map(|t| Tri {
            corners: t.corners.map(|c| Vertex {
                at: pivot.outside(c.at),
                uv: c.uv,
            }),
            smooth: t.smooth,
        }));
    }

    /// Turns everything added since `from` by half a turn around the vertical axis through the origin.
    pub fn half_turn(&mut self) {
        for t in &mut self.triangles {
            for c in &mut t.corners {
                c.at = v(-c.at.x, -c.at.y, c.at.z);
            }
        }
        if let Some(p) = &mut self.pivot {
            let turn = |q: V3| v(-q.x, -q.y, q.z);
            *p = Pivot {
                x: turn(p.x),
                y: turn(p.y),
                z: turn(p.z),
                at: turn(p.at),
            };
        }
    }
}

/// A wall for [`Part::wall`].
#[derive(Clone, Copy, Debug)]
pub struct Wall<'a> {
    pub corner: V3,
    pub across: V3,
    pub up: V3,
    pub openings: &'a [[f64; 4]],
    pub bands: &'a [(f64, Paint)],
    /// How deep the sides of the openings go; 0 leaves them out.
    pub reveal: f64,
    pub frame: Paint,
}

/// The place in the texture for every corner.
fn spread(points: &[V3], paint: Paint) -> [[f64; 2]; 4] {
    // corners of a unit square, for the paints which don't depend on the size
    const SQUARE: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    match paint {
        Paint::Piece([l, b, r, t]) => SQUARE.map(|[x, y]| [l + (r - l) * x, b + (t - b) * y]),
        Paint::Cell(n) => {
            let size = PALETTE_SHARE / CELLS;
            let (column, row) = (f64::from(n % CELLS as u8), f64::from(n / CELLS as u8));
            // away from the edges of the cell, so that small mipmaps don't mix the colours, and at hundredths, which
            // makes the files a good deal shorter
            let near = |cells: f64| ((cells + 0.25) * size * 100.0).ceil() / 100.0;
            let (left, bottom) = (near(column), near(1.0 / size - 1.0 - row));
            SQUARE.map(|[x, y]| [left + 0.02 * x, bottom + 0.02 * y])
        }
        Paint::Tile(size) => {
            let n = (points[1] - points[0]).cross(points[2] - points[0]);
            let (x, y, z) = (n.x.abs(), n.y.abs(), n.z.abs());
            std::array::from_fn(|i| {
                let p = points.get(i).copied().unwrap_or_default();
                let (a, b) = if z >= x && z >= y {
                    (p.x, p.y)
                } else if x >= y {
                    (p.y, p.z)
                } else {
                    (p.x, p.z)
                };
                [a / size, b / size]
            })
        }
    }
}

/// A whole model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub parts: Vec<Part>,
}

impl Model {
    pub fn new(parts: Vec<Part>) -> Self {
        Self { parts }
    }

    /// How many triangles it has.
    pub fn size(&self) -> usize {
        self.parts.iter().map(|p| p.triangles.len()).sum()
    }

    /// The axes of the nearest part above which has some of its own.
    fn above(&self, part: &Part) -> Option<Pivot> {
        let mut parent = part.parent.as_deref();
        while let Some(p) = parent.and_then(|n| self.parts.iter().find(|q| q.name == n)) {
            if p.pivot.is_some() {
                return p.pivot;
            }
            parent = p.parent.as_deref();
        }
        None
    }

    /// The text of the `.t3d`.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for part in &self.parts {
            self.write_part(part, &mut out);
        }
        out
    }

    fn write_part(&self, part: &Part, out: &mut String) {
        let above = self.above(part);
        let kind = match part.kind {
            Kind::Mesh => "mesh",
            Kind::Spot { .. } => "freespotlight",
        };
        // writing into a String can't fail
        let _ = write!(
            out,
            "parent: {}\ntype: {kind}\nname: {}\nanim: {}\n",
            part.parent.as_deref().unwrap_or("none"),
            part.name,
            part.animated
        );
        match part.kind {
            Kind::Mesh => {
                let _ = write!(
                    out,
                    "ambient: 255 255 255\ndiffuse: 255 255 255\nspecular: {}\nselfillum: {}\nwire: false\nwiresize: 1\nopacity: {}\nmap: {}\n",
                    if part.glass { "120 120 120" } else { "20 20 20" },
                    if part.screen {
                        "2".to_owned()
                    } else {
                        part.shines.to_string()
                    },
                    if part.glass { 0 } else { 100 },
                    part.texture,
                );
            }
            Kind::Spot {
                colour: [r, g, b],
                reach,
                cone,
                core,
            } => {
                let _ = write!(
                    out,
                    "diffuse: {r} {g} {b}\nselfillum: true\nnearattenstart: 0.5\nnearattenend: 1\nusenearatten: false\nfarattendecaytype: 1\nfardecayradius: {}\nfalloffangle: {}\nhotspotangle: {}\n",
                    num(reach, 1),
                    num(cone, 1),
                    num(core, 1),
                );
            }
        }
        let _ = write!(
            out,
            "maxdistance: {}\nmindistance: 0\n",
            if part.range > 0.0 {
                num(part.range, 0)
            } else {
                "-1".into()
            }
        );
        // all pivots are given in the axes of the model, but the file wants them in those of the part above
        let (none, base) = (
            Pivot::at(V3::default()),
            above.unwrap_or(Pivot::at(V3::default())),
        );
        // a part without axes of its own stays in those of the model, wherever it hangs
        let own = part.pivot.unwrap_or(none);
        let turn = |d: V3| v(d.dot(base.x), d.dot(base.y), d.dot(base.z));
        let m = Pivot {
            x: turn(own.x),
            y: turn(own.y),
            z: turn(own.z),
            at: base.inside(own.at),
        };
        let _ = write!(
            out,
            "transform:\n{} 0\n{} 0\n{} 0\n{} 1\n",
            nums(m.x, 6),
            nums(m.y, 6),
            nums(m.z, 6),
            nums(m.at, 4)
        );
        if part.kind != Kind::Mesh {
            return;
        }
        let _ = writeln!(out, "numverts: {}", part.triangles.len() * 3);
        for t in &part.triangles {
            let _ = writeln!(out, "{}", t.smooth);
            for c in t.corners {
                let _ = writeln!(
                    out,
                    "{} {} {}",
                    nums(own.inside(c.at), 3),
                    num(c.uv[0], 4),
                    num(c.uv[1], 4)
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn normal(t: &Tri) -> V3 {
        let c = t.corners.map(|c| c.at);
        (c[1] - c[0]).cross(c[2] - c[0])
    }

    #[test]
    fn boxes_and_bars_face_outward() {
        let mut p = Part::new("a", "x");
        p.block(v(-1.0, -2.0, -3.0), v(1.0, 2.0, 3.0), Paint::Tile(1.0));
        p.bar(v(0.0, 0.0, -1.0), v(0.0, 0.0, 1.0), (1.0, 0.5), 8, Paint::Cell(3));
        p.bar(v(-1.0, 0.0, 0.0), v(1.0, 0.0, 0.0), (0.5, 0.5), 8, Paint::Cell(3));
        assert_eq!(p.triangles.len(), 12 + 2 * (8 * 2 + 6 * 2));
        let steel = Paint::Cell(3);
        let profile = [
            (-1.0, 0.0, steel),
            (-1.0, 0.5, steel),
            (1.0, 0.7, steel),
            (1.0, 0.0, steel),
        ];
        p.lathe(v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), &profile, 6);
        for t in &p.triangles {
            let middle = (t.corners[0].at + t.corners[1].at + t.corners[2].at) * (1.0 / 3.0);
            assert!(normal(t).dot(middle) > 0.0, "{t:?}");
        }
    }

    #[test]
    fn slabs_face_outward() {
        let mut p = Part::new("a", "x");
        let outline = [v(-1.0, -0.5, 0.0), v(1.0, -0.5, 0.0), v(0.0, -0.5, 2.0)];
        p.slab(&outline, v(0.0, 1.0, 0.0), Paint::Cell(0), Paint::Cell(1));
        let inside = v(0.0, 0.0, 0.7);
        for t in &p.triangles {
            assert!(normal(t).dot(t.corners[0].at - inside) > 0.0, "{t:?}");
        }
    }

    #[test]
    fn walls_leave_the_openings_out() {
        let mut p = Part::new("a", "x");
        p.wall(&Wall {
            corner: v(0.0, 0.0, 0.0),
            across: v(10.0, 0.0, 0.0),
            up: v(0.0, 0.0, 3.0),
            openings: &[[1.0, 1.0, 2.0, 2.0], [4.0, 0.0, 5.0, 2.0]],
            bands: &[(0.0, Paint::Cell(0)), (1.5, Paint::Cell(1))],
            reveal: 0.0,
            frame: Paint::Cell(0),
        });
        let area: f64 = p.triangles.iter().map(|t| normal(t).length() * 0.5).sum();
        assert!((area - (30.0 - 1.0 - 2.0)).abs() < 1e-9);
        // seen from the back of the model, which is where its left side is on the left
        assert!(p.triangles.iter().all(|t| normal(t).y < 0.0));
    }

    #[test]
    fn a_moving_part_is_written_around_its_pivot() {
        let mut arm = Part::moving(
            "arm",
            "x",
            Pivot::facing(v(1.0, 2.0, 3.0), v(0.0, 0.0, 1.0), v(0.0, 1.0, 0.0)),
        );
        arm.tri(
            [v(1.0, 2.0, 3.0), v(1.0, 3.0, 3.0), v(1.0, 2.0, 5.0)],
            Paint::Cell(0),
        );
        let mut hand = Part::moving("hand", "x", Pivot::at(v(1.0, 2.0, 5.0))).child_of("arm");
        hand.tri(
            [v(1.0, 2.0, 5.0), v(1.0, 3.0, 5.0), v(1.0, 2.0, 6.0)],
            Paint::Cell(0),
        );
        let mut finger = Part::moving("finger", "x", Pivot::at(v(1.0, 2.0, 5.5))).child_of("hand");
        finger.tri(
            [v(1.0, 2.0, 5.5), v(1.0, 2.75, 5.5), v(1.0, 2.0, 5.75)],
            Paint::Cell(0),
        );
        let text = Model::new(vec![arm, hand, finger]).text();
        // half a metre further out on the hand, whose y is the way out from the arm
        assert!(
            text.contains("\n0 0.75 0 ") && text.contains("\n0 0 0.25 "),
            "{text}"
        );
        assert!(text.contains("1 2 3 1\n"), "{text}");
        // up is forward for the arm: two metres above the pivot is y = 2
        assert!(text.contains("\n0 2 0 "), "{text}");
        assert!(text.contains("\n0 2 0 1\n"), "{text}");
        assert!(text.contains("parent: arm"), "{text}");
    }
}
