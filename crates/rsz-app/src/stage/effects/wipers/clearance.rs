// SPDX-License-Identifier: MPL-2.0
//! What stands still around the glass, so that no wiper goes through it.

use std::collections::HashSet;

use rsz_core::glam::{Mat4, Vec2, Vec3};
use rsz_model::{Model, SubmodelId, Surface};
use rsz_render::windscreen::Pane;

use super::look::{BESIDE, flat};
use super::shape::Shape;
use super::sweep::{Role, Sweep};
use super::{PLACES, Piece, Wiper};
use crate::stage::effects::glass::GlassOfCab;
use crate::stage::effects::known::is_wet;

/// The side of a square the surfaces are kept by, metres.
const SQUARE: f32 = 0.01;

/// The most squares to a side.
const MOST: usize = 500;

/// A place farther than this below the outside of something is behind it and not in it, metres.
const DEEPEST: f32 = 0.12;

/// Places of a wiper closer than this are one, metres.
const FINE: f32 = 0.004;

/// The rubber of the blade gives way so far, metres.
const RUBBER: f32 = 0.001;

/// A blade over the glass is let down on it by no more than this, metres.
const LOWERED: f32 = 0.06;

/// What the model has so deep in the vehicle isn't seen, metres.
const INSIDE: f32 = 0.03;

/// What is so near to the axle, as a share of the arm and in metres, stays where the model has it.
const AXLE: f32 = 0.12;
const AXLE_WIDTH: f32 = 0.06;

/// A triangle of a submodel of one of some models.
pub(super) type Own = (usize, SubmodelId, u32);

/// The surfaces over and around a pane, by squares of it.
pub(super) struct Standing {
    low: Vec2,
    columns: usize,
    rows: usize,
    /// How far out each is, the innermost first, and whether it is the outside of something.
    surfaces: Vec<Vec<(f32, bool)>>,
    /// How far out the outermost glass is. Not a number where there is none.
    glass: Vec<f32>,
}

impl Standing {
    /// Of all that is drawn of some models but what moves.
    pub(super) fn of(models: &[&Model], pane: &Pane, moving: &HashSet<Own>) -> Self {
        let half = pane.half + BESIDE;
        let count = |half: f32| ((half * 2.0 / SQUARE).ceil() as usize).clamp(1, MOST);
        let (columns, rows) = (count(half.x), count(half.y));
        let mut own = Self {
            low: -half,
            columns,
            rows,
            surfaces: vec![Vec::new(); columns * rows],
            glass: vec![f32::NAN; columns * rows],
        };
        for (model, number) in models.iter().zip(0..) {
            for part in model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0)) {
                let is_glass = matches!(&part.submodel.surface, Surface::Material(name) if is_wet(name));
                let vertices = part.geometry.vertices();
                let places: Vec<Vec3> = vertices
                    .iter()
                    .map(|vertex| flat(pane, part.transform.transform_point3(vertex.position)))
                    .collect();
                let (triangles, _) = part.geometry.indices().as_chunks::<3>();
                for (triangle, at) in triangles.iter().zip(0..) {
                    let [a, b, c] = triangle.map(|corner| places[corner as usize]);
                    let near =
                        a.z.max(b.z).max(c.z) > -pane.bent - 0.4 && a.z.min(b.z).min(c.z) < pane.bent + 0.8;
                    if !near || moving.contains(&(number, part.id, at)) {
                        continue;
                    }
                    let normal: Vec3 = triangle
                        .iter()
                        .map(|corner| vertices[*corner as usize].normal)
                        .sum();
                    let looks_out = part.transform.transform_vector3(normal).dot(pane.out) > 0.0;
                    own.add([a, b, c], is_glass, looks_out);
                }
            }
        }
        for surfaces in &mut own.surfaces {
            surfaces.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        own
    }

    fn add(&mut self, corners: [Vec3; 3], is_glass: bool, looks_out: bool) {
        let size = Vec2::new(self.columns as f32, self.rows as f32);
        let [a, b, c] = corners.map(|corner| (corner.truncate() - self.low) / SQUARE);
        let area = (b - a).perp_dot(c - a);
        if area.abs() < 1e-6 || !area.is_finite() {
            return;
        }
        let low = a.min(b).min(c).floor().max(Vec2::ZERO);
        let high = a.max(b).max(c).ceil().min(size);
        for row in low.y as usize..high.y.max(0.0) as usize {
            for column in low.x as usize..high.x.max(0.0) as usize {
                let place = Vec2::new(column as f32 + 0.5, row as f32 + 0.5);
                let u = (place - a).perp_dot(c - a) / area;
                let v = (b - a).perp_dot(place - a) / area;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                    let [from, one, other] = corners.map(|corner| corner.z);
                    let out = from + (one - from) * u + (other - from) * v;
                    let at = row * self.columns + column;
                    self.surfaces[at].push((out, is_glass || looks_out));
                    if is_glass {
                        self.glass[at] = self.glass[at].max(out);
                    }
                }
            }
        }
    }

    fn square(&self, place: Vec2) -> Option<usize> {
        let at = (place - self.low) / SQUARE;
        if at.cmplt(Vec2::ZERO).any() || !at.is_finite() {
            return None;
        }
        let (column, row) = (at.x as usize, at.y as usize);
        (column < self.columns && row < self.rows).then_some(row * self.columns + column)
    }

    /// How far out the glass is at a place, or the nearest glass within half a metre.
    pub(super) fn glass(&self, place: Vec2) -> Option<f32> {
        let at = |place: Vec2| {
            let out = self.glass.get(self.square(place)?).copied();
            out.filter(|out| !out.is_nan())
        };
        let ways = || (0..8).map(|way| Vec2::from_angle(way as f32 * std::f32::consts::FRAC_PI_4));
        at(place).or_else(|| {
            (1..=50).find_map(|step| ways().find_map(|way| at(place + way * (step as f32 * SQUARE))))
        })
    }

    /// Whether one sees glass at a place, and not the frame before it.
    pub(super) fn is_open(&self, place: Vec2) -> bool {
        let Some(at) = self.square(place) else {
            return false;
        };
        let glass = self.glass[at];
        // some millimetres, for the glass is let into the frame
        let is_frame =
            |(out, is_outside): &(f32, bool)| *is_outside && *out > glass + 0.004 && *out < glass + DEEPEST;
        !glass.is_nan() && !self.surfaces[at].iter().any(is_frame)
    }

    /// Whether a place is well inside the vehicle, as the axle of a wiper is.
    fn is_inside(&self, place: Vec3) -> bool {
        let surfaces = self.square(place.truncate()).and_then(|at| self.surfaces.get(at));
        let next = surfaces.and_then(|all| all.iter().find(|(out, _)| *out > place.z));
        // the glass is let into the body, so what is behind it is behind the walls as well
        self.glass(place.truncate())
            .is_some_and(|glass| place.z < glass - INSIDE)
            || next.is_some_and(|(out, is_outside)| *is_outside && *out > place.z + INSIDE)
    }

    /// The share of the places around one, some centimetres from it, at which one sees glass.
    pub(super) fn open_around(&self, place: Vec2) -> f32 {
        let ways = (0..24).map(|way| Vec2::from_angle(way as f32 * std::f32::consts::TAU / 24.0));
        ways.filter(|way| self.is_open(place + *way * 0.08)).count() as f32 / 24.0
    }

    /// How far a place is over what stands below it, or how deep it is in that if it is negative. Nothing where there is nothing.
    pub(super) fn height(&self, place: Vec3) -> Option<f32> {
        let surfaces = self.surfaces.get(self.square(place.truncate())?)?;
        let first = surfaces.partition_point(|(out, _)| *out <= place.z);
        // what looks inwards is the back of something else, which is before the glass as a rail is
        let over = surfaces[first..].iter().take_while(|(_, is_outside)| *is_outside);
        let over = over
            .map(|(out, _)| place.z - out)
            .take_while(|height| *height > -DEEPEST);
        over.last().or_else(|| {
            let below = surfaces[..first].iter().rev().find(|(_, is_outside)| *is_outside);
            below.map(|(out, _)| place.z - out)
        })
    }
}

/// A place on a wiper.
#[derive(Clone, Copy, Debug)]
pub(super) struct Grain {
    place: Vec3,
    role: Role,
    /// Which part of a lift of the blade it takes part in.
    pub(super) share: f32,
    /// It may be so deep in what stands, metres.
    deep: f32,
}

/// The places of a wiper which mustn't go into anything, some millimetres from each other.
pub(super) fn grains_of(shape: &Shape, sweep: &Sweep, standing: &Standing) -> Vec<Grain> {
    let mut known = HashSet::new();
    let mut found = Vec::new();
    for triangle in &shape.triangles {
        let role = sweep.role(triangle);
        if role == Role::Still {
            continue;
        }
        for place in grains(triangle.corners) {
            if !known.insert(((place / FINE).round().as_ivec3().to_array(), role)) {
                continue;
            }
            let share = sweep.share(role, place.truncate());
            // the axle goes through the body
            let is_axle = sweep
                .pivots()
                .any(|pivot| pivot.distance(place.truncate()) < AXLE_WIDTH);
            if share < AXLE || is_axle || standing.is_inside(place) {
                continue;
            }
            let deep = standing.height(place).map_or(0.0, |height| -height).max(RUBBER);
            found.push(Grain {
                place,
                role,
                share,
                deep,
            });
        }
    }
    found
}

/// How far a blade has to be lifted at places evenly along its way to touch what stands and not to go into it. Negative: it is let down.
pub(super) fn lifts(
    sweep: &Sweep,
    grains: &[Grain],
    standing: &Standing,
    angle: &impl Fn(usize) -> f32,
    out: &impl Fn(Vec2) -> f32,
) -> Vec<f32> {
    let lift = |place: usize| {
        let angle = angle(place);
        let ways = sweep
            .roles()
            .map(|role| (role, sweep.movement(role, angle, 0.0, out)));
        let ways: Vec<_> = ways.collect();
        let needed = grains.iter().filter_map(|grain| {
            let (_, way) = ways.iter().find(|(role, _)| *role == grain.role)?;
            let height = standing.height(way.transform_point3(grain.place))?;
            Some((-height - grain.deep) / grain.share)
        });
        let needed = needed.fold(-LOWERED, f32::max);
        // it leaves its place gradually
        if needed < 0.0 {
            needed * (place as f32 / 4.0).min(1.0)
        } else {
            needed
        }
    };
    (0..=PLACES).map(lift).collect()
}

/// How far a wiper goes into what stands still, on its way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Depth {
    /// Farther than where the model has it, metres.
    pub more: f32,
    /// At which share of the way, 0 to 1.
    pub along: f32,
    /// What goes there, from the pivot, metres.
    pub from_pivot: f32,
}

/// Each wiper's worst place.
pub fn depths(models: &[&Model], glass: &GlassOfCab, wipers: &[Wiper]) -> Vec<Depth> {
    let moving = wipers.iter().flat_map(|wiper| &wiper.pieces);
    let moving = moving.flat_map(|piece| {
        piece
            .triangles
            .iter()
            .map(|own| (piece.model, piece.submodel, *own))
    });
    let moving: HashSet<Own> = moving.collect();
    let of = |wiper: &Wiper| {
        let mut worst = Depth::default();
        let Some(pane) = glass.panes.list().get(wiper.pane) else {
            return worst;
        };
        let standing = Standing::of(models, pane, &moving);
        for piece in &wiper.pieces {
            let Some(submodel) = models
                .get(piece.model)
                .and_then(|model| model.get(piece.submodel))
            else {
                continue;
            };
            let rest = models[piece.model].rest_transforms()[piece.submodel.index()];
            let Some(geometry) = submodel.geometry() else {
                continue;
            };
            let (triangles, _) = geometry.indices().as_chunks::<3>();
            for own in &piece.triangles {
                let corners = triangles[*own as usize]
                    .map(|corner| rest.transform_point3(geometry.vertices()[corner as usize].position));
                for place in grains(corners) {
                    let from_pivot = place.distance(wiper.pivot);
                    if from_pivot < 0.08 || standing.is_inside(flat(pane, place)) {
                        continue;
                    }
                    let depth = |step: usize| {
                        let height = standing.height(flat(pane, piece.way[step].transform_point3(place)));
                        height.map_or(0.0, |height| (-height).max(0.0))
                    };
                    let own = depth(0);
                    for step in 1..=PLACES {
                        let more = depth(step) - own;
                        if more > worst.more {
                            worst = Depth {
                                more,
                                along: step as f32 / PLACES as f32,
                                from_pivot,
                            };
                        }
                    }
                }
            }
        }
        worst
    };
    wipers.iter().map(of).collect()
}

/// How far what of a wiper touches where the model has it comes apart on the way, metres: as little as its joints have play.
pub fn torn(models: &[&Model], wiper: &Wiper) -> f32 {
    let corners = |piece: &Piece| -> Vec<Vec3> {
        let Some(model) = models.get(piece.model) else {
            return Vec::new();
        };
        let rest = model.rest_transforms()[piece.submodel.index()];
        let Some(geometry) = model.get(piece.submodel).and_then(|submodel| submodel.geometry()) else {
            return Vec::new();
        };
        let (triangles, _) = geometry.indices().as_chunks::<3>();
        let own = piece
            .triangles
            .iter()
            .filter_map(|own| triangles.get(*own as usize));
        let places = own.map(|own| {
            own.map(|corner| rest.transform_point3(geometry.vertices()[corner as usize].position))
        });
        places.flat_map(grains).collect()
    };
    // what moves as one, of whatever submodels it is
    let mut parts: Vec<(&[Mat4], Vec<Vec3>)> = Vec::new();
    for piece in &wiper.pieces {
        match parts.iter_mut().find(|(way, _)| *way == piece.way) {
            Some((_, places)) => places.extend(corners(piece)),
            None => parts.push((&piece.way, corners(piece))),
        }
    }
    let mut worst = 0.0_f32;
    for (number, (one, places)) in parts.iter().enumerate() {
        for (other, others) in &parts[number + 1..] {
            // the hubs of two rods may slide along each other, but not what hangs together
            let turned = |way: &[Mat4]| way[PLACES] * way[0].inverse();
            let is_joint = turned(one).x_axis.distance(turned(other).x_axis) > 0.1;
            let near = if is_joint { 0.012 } else { 0.0005 };
            let pairs = places.iter().flat_map(|a| others.iter().map(move |b| (*a, *b)));
            let away = pairs.filter(|(a, b)| a.distance(*b) < near).map(|(a, b)| {
                let at = |place: usize| {
                    one[place]
                        .transform_point3(a)
                        .distance(other[place].transform_point3(b))
                };
                (0..=PLACES).map(at).fold(0.0, f32::max)
            });
            worst = away.reduce(f32::min).map_or(worst, |away| worst.max(away));
        }
    }
    worst
}

/// Places along the sides of a triangle.
pub(super) fn grains(corners: [Vec3; 3]) -> impl Iterator<Item = Vec3> {
    (0..3).flat_map(move |side| {
        let (from, to) = (corners[side], corners[(side + 1) % 3]);
        let steps = (from.distance(to) / 0.02).ceil().clamp(1.0, 200.0) as u32;
        (0..steps).map(move |step| from.lerp(to, step as f32 / steps as f32))
    })
}

/// How near two wipers come to each other at some of the [`PLACES`] along their way, metres.
pub fn nearest(one: &Wiper, other: &Wiper, places: impl Iterator<Item = usize>) -> f32 {
    let away = |place: usize| {
        let (from, to) = (one.skeleton(place), other.skeleton(place));
        let pairs = from.iter().flat_map(|a| to.iter().map(move |b| apart(*a, *b)));
        pairs.fold(f32::MAX, f32::min)
    };
    places.map(away).fold(f32::MAX, f32::min)
}

/// How far two straight lines between their ends are from each other.
fn apart(one: [Vec3; 2], other: [Vec3; 2]) -> f32 {
    const STEPS: u32 = 24;
    let place = |line: [Vec3; 2], step: u32| line[0].lerp(line[1], step as f32 / STEPS as f32);
    let to_line = |place: Vec3| {
        let way = other[1] - other[0];
        let share = ((place - other[0]).dot(way) / way.length_squared().max(1e-9)).clamp(0.0, 1.0);
        place.distance(other[0] + way * share)
    };
    (0..=STEPS)
        .map(|step| to_line(place(one, step)))
        .fold(f32::MAX, f32::min)
}
