// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/vk14/mat_bugs_windscreen.frag
//! The marks of the insects on a pane. Each cell of a grid over the glass has its own mark or none, always the same one, which
//! appears at its moment as the glass gets dirty. A blade takes them away, and other ones come after it.

use rsz_core::End;

use super::{BLADES, Blades};
use crate::glass::GlassInsects;

/// The glass is as dirty as it gets after so many seconds at 100 km/h.
const FILL_TIME: f64 = 3600.0;
/// A mark takes so many seconds to appear.
const FADE_TIME: f64 = 0.15;
/// The glass was clean at this time.
const START_TIME: f32 = 0.0;
/// The moment of a place whose blade isn't known.
const UNKNOWN_TIME: f32 = -1000.0;

/// What made a mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// A dried drop.
    Speck,
    Insect,
    /// A big one, now and then.
    Big,
    /// A huge one, about one on a pane.
    Huge,
}

impl MarkKind {
    /// From the biggest: the grid is so many times finer than that of the insects, this share of its cells has a mark in the end,
    /// and the seed.
    const LAYERS: [(MarkKind, f32, f64, u32); 4] = [
        (MarkKind::Huge, 1.0 / 5.0, 0.02, 13),
        (MarkKind::Big, 1.0 / 2.5, 0.015, 11),
        (MarkKind::Insect, 1.0, 0.15, 3),
        (MarkKind::Speck, 2.5, 0.12, 0),
    ];
}

/// A mark on a pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splat {
    pub kind: MarkKind,
    /// Its middle, in the coordinates of the texture of the glass.
    pub center: [f32; 2],
    /// Its width there.
    pub size: f32,
    /// Its height against its width.
    pub shape: f32,
    /// Radians.
    pub angle: f32,
    pub mirrored: bool,
    /// Which of four pictures it has.
    pub picture: u8,
    /// How bright it is, about 1.
    pub tone: f32,
    /// How much of it there is, 0 .. 1: just met .. whole.
    pub fresh: f32,
}

/// A glass.
#[derive(Clone, Copy)]
pub struct Pane<'a> {
    /// The end of the vehicle it is at; `None` for a glass of another vehicle, which takes the insects of both.
    pub end: Option<End>,
    /// How much it faces along the vehicle: the cosine of the angle of its normal, without a sign. Side windows get none.
    pub facing: f64,
    /// Cells of the grid of the insects across it, 1 .. 300, one cell being about an insect (`raindrop_grid_size`).
    pub grid: f32,
    /// The wiper mask at a place of the glass: for each blade 0 where it doesn't go, else how far out it passes there, 0 .. 1.
    pub mask: &'a dyn Fn(f32, f32) -> [f32; BLADES],
}

impl std::fmt::Debug for Pane<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pane")
            .field("end", &self.end)
            .field("facing", &self.facing)
            .field("grid", &self.grid)
            .finish_non_exhaustive()
    }
}

fn smooth(from: f64, to: f64, value: f64) -> f64 {
    crate::motion::smoothstep(from, to, value)
}

fn hash(mut s: u32) -> u32 {
    s ^= 2_747_636_419;
    for _ in 0..2 {
        s = s.wrapping_mul(2_654_435_769);
        s ^= s >> 16;
    }
    s.wrapping_mul(2_654_435_769)
}

fn combine(seed: u32, value: u32) -> u32 {
    seed ^ hash(value)
        .wrapping_add(0x9e37_79b9)
        .wrapping_add(seed << 6)
        .wrapping_add(seed >> 2)
}

fn seed_of(cell: [f32; 2], salt: u32) -> Seed {
    let [x, y] = cell.map(|value| value as i32 as u32);
    Seed(combine(combine(hash(x), y), salt))
}

struct Seed(u32);

impl Seed {
    fn unit(&mut self) -> f32 {
        self.0 = hash(self.0);
        self.0 as f32 * 2.328_306_4e-10
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}

/// When a place of the glass was wiped last.
enum Wiped {
    /// No blade goes there.
    Never,
    /// One does, but nobody knows when it did.
    Unknown,
    At {
        time: f32,
        met: f64,
    },
}

/// When a blade went over a place last, by which side of its sweep it is on.
fn wiped(mask: [f32; BLADES], blades: &Blades, end: Option<End>) -> Wiped {
    let mut wiped = Wiped::Never;
    for (blade, mask) in mask.into_iter().enumerate() {
        if !(mask > 0.001) {
            continue;
        }
        let place = blades.place[blade];
        let out = place <= 1.0;
        let passed = if out {
            mask <= place
        } else {
            1.0 - mask <= 2.0 - place
        };
        let moment = if out == passed {
            blades.out[blade]
        } else {
            blades.back[blade]
        };
        let known = moment.and_then(|moment| {
            let met = moment.met?;
            let met = end.map_or(met[End::Front] + met[End::Rear], |end| met[end]);
            Some((moment.time as f32, met))
        });
        match (known, &wiped) {
            (None, Wiped::Never) => wiped = Wiped::Unknown,
            (Some((time, _)), Wiped::At { time: other, .. }) if time <= *other => {}
            (Some((time, met)), _) => wiped = Wiped::At { time, met },
            _ => {}
        }
    }
    wiped
}

/// The marks on a pane as they are now, the biggest first, `most` of them at most (then all kinds are the sparser). Goes through all
/// the cells, about 1 to 4 ms, so it isn't for every frame: the marks change a few times a minute, and when a blade has passed.
pub fn splats(insects: &GlassInsects, cab: End, pane: &Pane<'_>, most: usize, out: &mut Vec<Splat>) {
    let met = insects.met();
    let facing = pane.facing.abs().min(1.0);
    let (share, met) = match pane.end {
        // as the area it shows to the way, none when nearly along it
        Some(end) => {
            let share = facing * smooth(0.05, 0.20, facing);
            (share, met[end] * share)
        }
        None => (1.0, met[End::Front] + met[End::Rear]),
    };
    if !(met > 0.0) || most == 0 {
        return;
    }
    let grid = if pane.grid.is_finite() {
        pane.grid.ceil().clamp(1.0, 300.0)
    } else {
        1.0
    };
    let blades = insects.blades(cab);
    let cells = |scale: f32| f64::from(grid * scale) * f64::from(grid * scale);
    let all: f64 = MarkKind::LAYERS
        .iter()
        .map(|layer| cells(layer.1) * layer.2)
        .sum();
    let thin = (most as f64 / all).min(1.0);
    let limit = out.len() + most;
    for (kind, scale, density, salt) in MarkKind::LAYERS {
        let grid = grid * scale;
        let count = grid.ceil() as u32;
        for row in 0..count {
            for column in 0..count {
                if out.len() >= limit {
                    return;
                }
                let cell = [column as f32, row as f32];
                let layer = Layer {
                    kind,
                    grid,
                    density: density * thin,
                    salt,
                };
                let place = cell.map(|value| (value + 0.5) / grid);
                let progress = || {
                    let (base, met) = match wiped((pane.mask)(place[0], place[1]), blades, pane.end) {
                        Wiped::Never => (START_TIME, met),
                        Wiped::Unknown => (UNKNOWN_TIME, met.min(FILL_TIME)),
                        Wiped::At { time, met: then } => (time, (met - then * share).max(0.0)),
                    };
                    (base, met / FILL_TIME)
                };
                out.extend(layer.mark(cell, progress));
            }
        }
    }
}

struct Layer {
    kind: MarkKind,
    grid: f32,
    density: f64,
    salt: u32,
}

impl Layer {
    fn mark(&self, cell: [f32; 2], progress: impl Fn() -> (f32, f64)) -> Option<Splat> {
        // dirt is patchy: big areas get more of it than others
        let patch = cell.map(|value| (value / 8.0).floor());
        let speck = self.kind == MarkKind::Speck;
        let patches = if speck { 107 } else { self.salt + 100 };
        let density = (self.density as f32 * seed_of(patch, patches).range(0.4, 1.6)).clamp(0.0, 1.0);
        if speck {
            return self.speck(cell, density, progress);
        }
        // whether the cell can have a mark at all, and, anew after each wipe, whether it has one: together as often as `density`
        let most = (2.0 * density).min(1.0);
        if seed_of(cell, self.salt + 31).unit() > most {
            return None;
        }
        let (base, progress) = progress();
        let mut seed = seed_of(cell, self.salt ^ base.to_bits());
        if progress <= 0.0 || seed.unit() * most > density {
            return None;
        }
        let appears = f64::from(seed.unit());
        if progress < appears {
            return None;
        }
        let fresh = smooth(appears, appears + FADE_TIME / FILL_TIME, progress) as f32;
        let center = [seed.unit(), seed.unit()];
        Some(Splat {
            kind: self.kind,
            center: [0, 1].map(|axis| (cell[axis] + center[axis]) / self.grid),
            size: seed.range(0.6, 1.2) / self.grid * (0.7 + 0.3 * fresh),
            shape: 1.0,
            angle: seed.unit() * std::f32::consts::TAU,
            mirrored: seed.unit() < 0.5,
            picture: ((seed.unit() * 4.0) as u8).min(3),
            tone: seed.range(0.8, 1.15),
            fresh,
        })
    }

    fn speck(&self, cell: [f32; 2], density: f32, progress: impl Fn() -> (f32, f64)) -> Option<Splat> {
        let (base, progress) = progress();
        let mut seed = seed_of(cell, 7 ^ base.to_bits());
        if progress <= 0.0 || seed.unit() > density || progress < f64::from(seed.unit()) {
            return None;
        }
        // always inside its cell
        let radius = 0.30 * seed.range(0.5, 1.0);
        let center =
            [0, 1].map(|axis: usize| (cell[axis] + radius + seed.unit() * (1.0 - 2.0 * radius)) / self.grid);
        let angle = seed.unit() * std::f32::consts::TAU;
        Some(Splat {
            kind: self.kind,
            center,
            size: 2.0 * radius / self.grid,
            shape: seed.range(0.6, 1.0),
            angle,
            mirrored: false,
            picture: ((seed.unit() * 4.0) as u8).min(3),
            tone: seed.range(0.8, 1.15),
            fresh: 1.0,
        })
    }
}
