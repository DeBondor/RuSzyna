// SPDX-License-Identifier: MPL-2.0
//! The wipers RuSzyna gives to the few vehicles whose model has none at all ([`super::wipers`] looks for them first): where they stand on the
//! glass, how far they sweep, and how they are drawn.
//!
//! The switch and the strokes are in the simulation ([`rsz_vehicle::own_wipers`]); here is only what one sees, worked out of the panes of the
//! glass and the eyes of the driver, so nobody has to describe a vehicle.

use rsz_core::End;
use rsz_core::glam::{DMat4, DVec3, Mat3, Mat4, Vec2, Vec3, Vec4};
use rsz_render::frame::Instance;
use rsz_render::material::{Features, MaterialDesc};
use rsz_render::mesh::MeshVertex;
use rsz_render::windscreen::{Blade, Pane};
use rsz_render::{MaterialId, ModelId, PreparedModel};

use super::glass::GlassOfCab;

/// The name of the model all parts of the wipers are made of: a box of one metre.
pub const MODEL: &str = "wiper of our own";
/// A pane the driver looks through is at least so wide and high, half of it, metres.
const LEAST: f32 = 0.17;
/// One wiper is enough for a pane up to this width, metres.
const NARROW: f32 = 1.45;
/// The longest arm, and the shortest which is worth it, metres.
const LONGEST: f32 = 1.15;
const SHORTEST: f32 = 0.25;
/// The blade begins at this share of the arm.
const INNER: f32 = 0.24;
/// The arm goes no farther from upright, radians.
const FLATTEST: f32 = 1.45;
/// Steps of an angle when it is looked for.
const STEP: f32 = 0.05;
/// What the driver has to see is around the middle of his view within this distance, metres.
const VIEW: f32 = 0.42;
/// The driver looks at the track this much below the horizon.
const DOWN: f32 = 0.06;
/// The pieces of a blade, so that it can follow a bent glass.
const PIECES: usize = 6;

/// A wiper on a pane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    /// Which pane.
    pane: usize,
    /// Where it turns, from the middle of the pane, metres.
    pivot: Vec2,
    /// From there to the ends of the blade, metres.
    reach: [f32; 2],
    /// Its angles from upright where it is parked and at the far end, radians, to the right as seen from outside.
    angles: [f32; 2],
}

/// The wipers of our own of each end, by [`End::index`].
pub type Arms = [Vec<Arm>; 2];

/// The glass one looks through from a place towards an end: the pane and the place on it, from its middle.
fn seen_through(glass: &GlassOfCab, eyes: Vec3, end: End) -> Option<(usize, Vec2)> {
    let ahead = if end == End::Front { 1.0 } else { -1.0 };
    let way = Vec3::new(0.0, -DOWN, ahead);
    let panes = glass.panes.list().iter().enumerate();
    let found = panes
        .filter(|(_, pane)| is_ahead(pane, eyes, ahead))
        .map(|(number, pane)| {
            let far = (pane.centre - eyes).dot(pane.out) / way.dot(pane.out);
            let from = eyes + way * far - pane.centre;
            let flat = Vec2::new(from.dot(pane.right), from.dot(pane.up));
            let within = flat.clamp(-pane.half * 0.8, pane.half * 0.8);
            (number, within, flat.distance(within), far)
        });
    let found = found.filter(|(_, _, beside, far)| *far > 0.0 && *beside < 0.6);
    // of two one behind the other the outer one
    found
        .min_by(|a, b| (a.2 - a.3 * 0.05).total_cmp(&(b.2 - b.3 * 0.05)))
        .map(|(number, place, ..)| (number, place))
}

/// The middle of what a driver sees of the track through the glass, in the frame of the model. Nothing where no glass is before him.
pub fn view(glass: &GlassOfCab, eyes: Vec3, end: End) -> Option<Vec3> {
    let (number, place) = seen_through(glass, eyes, end)?;
    let pane = glass.panes.list().get(number)?;
    Some(pane.centre + pane.right * place.x + pane.up * place.y)
}

pub(super) fn is_ahead(pane: &Pane, eyes: Vec3, ahead: f32) -> bool {
    pane.out.z * ahead > 0.35 && (pane.centre.z - eyes.z) * ahead > 0.0 && pane.half.min_element() > LEAST
}

/// Finds places for the wipers of an end: one before the eyes of the driver, and a second one on wide glass or on the pane beside.
pub fn stand(glass: &GlassOfCab, eyes: Vec3, end: End) -> Vec<Arm> {
    let Some((number, view)) = seen_through(glass, eyes, end) else {
        return Vec::new();
    };
    let ahead = if end == End::Front { 1.0 } else { -1.0 };
    let panes = glass.panes.list();
    let Some(first) = best(glass, number, view, None) else {
        return Vec::new();
    };
    let mut arms = vec![first];
    let own = &panes[number];
    if own.half.x * 2.0 > NARROW {
        // the other half of the same pane
        let away = if view.x.abs() > 0.2 {
            -view.x.signum()
        } else if first.pivot.x > 0.0 {
            -1.0
        } else {
            1.0
        };
        let other = Vec2::new(away * own.half.x * 0.5, view.y);
        arms.extend(best(glass, number, other, Some(&first)));
    } else {
        let mut others: Vec<usize> = (0..panes.len())
            .filter(|other| *other != number && is_ahead(&panes[*other], eyes, ahead))
            .filter(|other| panes[*other].area > own.area * 0.4 && panes[*other].out.dot(own.out) > 0.6)
            .filter(|other| (panes[*other].centre - own.centre).dot(own.right).abs() > own.half.x)
            .collect();
        others.sort_by(|a, b| panes[*b].area.total_cmp(&panes[*a].area));
        arms.extend(
            others
                .first()
                .and_then(|other| best(glass, *other, Vec2::new(0.0, view.y), None)),
        );
    }
    arms
}

/// How much a place counts for a driver who looks through another.
pub(super) fn worth(place: Vec2, view: Vec2) -> f32 {
    (-(place - view).length_squared() / (VIEW * VIEW)).exp()
}

fn way(angle: f32) -> Vec2 {
    Vec2::new(angle.sin(), angle.cos())
}

/// Tries places along the lower edge of a pane, and takes the arm which wipes the most of what is looked through and stands out of the way when it is
/// parked. `beside`: another one on the same pane, which it goes along with and keeps off.
fn best(glass: &GlassOfCab, number: usize, view: Vec2, beside: Option<&Arm>) -> Option<Arm> {
    let pane = glass.panes.list().get(number)?;
    let is_glass = |place: Vec2| {
        let at = place / pane.half * 0.5 + 0.5;
        at.cmpge(Vec2::ZERO).all() && at.cmple(Vec2::ONE).all() && glass.at(number, at).is_some()
    };
    let mut found: Option<(f32, Arm)> = None;
    for place in 0..17 {
        let x = (place as f32 / 8.0 - 1.0) * pane.half.x * 0.94;
        if beside.is_some_and(|other| (other.pivot.x - x).abs() < other.reach[1] * 0.55) {
            continue;
        }
        // the lower edge of the glass there, which isn't always that of its frame
        let rows = (0..40).map(|row| -pane.half.y + row as f32 / 40.0 * pane.half.y * 2.0);
        let Some(low) = rows.map(|y| Vec2::new(x, y)).find(|place| is_glass(*place)) else {
            continue;
        };
        let pivot = low + Vec2::Y * 0.015;
        let highest = (pane.half.y - pivot.y - 0.03).min(LONGEST);
        for share in [1.0, 0.88, 0.75, 0.6] {
            let far = highest * share;
            if far < SHORTEST {
                continue;
            }
            let near = far * INNER;
            let fits = |angle: f32| {
                [near, (near + far) * 0.5, far]
                    .iter()
                    .all(|reach| is_glass(pivot + way(angle) * *reach))
            };
            for (from, to) in ranges(&fits) {
                if to - from < 0.5 {
                    continue;
                }
                // parked where it is the less in the way
                let hides = |angle: f32| -> f32 {
                    (0..5)
                        .map(|step| {
                            worth(
                                pivot + way(angle) * (near + (far - near) * step as f32 / 4.0),
                                view,
                            )
                        })
                        .sum()
                };
                let angles = if hides(from) <= hides(to) {
                    [from, to]
                } else {
                    [to, from]
                };
                let wiped: f32 = samples(view)
                    .filter(|place| {
                        let from_pivot = *place - pivot;
                        let (reach, angle) = (from_pivot.length(), from_pivot.x.atan2(from_pivot.y));
                        (near..=far).contains(&reach) && (from..=to).contains(&angle) && is_glass(*place)
                    })
                    .map(|place| worth(place, view))
                    .sum();
                let from_pivot = view - pivot;
                let is_seen = (near..=far).contains(&from_pivot.length())
                    && (from..=to).contains(&from_pivot.x.atan2(from_pivot.y));
                let score = wiped - 1.2 * hides(angles[0]) + if is_seen { 10.0 } else { 0.0 };
                if found.is_none_or(|(most, _)| score > most) {
                    let reach = [near, far];
                    found = Some((
                        score,
                        Arm {
                            pane: number,
                            pivot,
                            reach,
                            angles,
                        },
                    ));
                }
            }
        }
    }
    found.map(|(_, arm)| arm)
}

/// The spans of angles an arm fits on the glass at.
fn ranges(fits: &impl Fn(f32) -> bool) -> Vec<(f32, f32)> {
    let steps = (FLATTEST / STEP) as i32;
    let mut spans: Vec<(f32, f32)> = Vec::new();
    let mut open = false;
    for step in -steps..=steps {
        let angle = step as f32 * STEP;
        if !fits(angle) {
            open = false;
            continue;
        }
        match spans.last_mut().filter(|_| open) {
            Some(span) => span.1 = angle,
            None => spans.push((angle, angle)),
        }
        open = true;
    }
    spans
}

fn samples(view: Vec2) -> impl Iterator<Item = Vec2> {
    (-9..=9).flat_map(move |x| (-9..=9).map(move |y| view + Vec2::new(x as f32, y as f32) * 0.08))
}

impl Arm {
    /// Its angle on its way: 0 parked, 1 at the far end. It begins and ends softly, as those of the content.
    fn angle(&self, along: f32) -> f32 {
        let along = along.clamp(0.0, 1.0);
        self.angles[0] + (self.angles[1] - self.angles[0]) * (along * along * (3.0 - 2.0 * along))
    }

    /// A place on the glass and out of it, in the frame of the model.
    fn on_glass(&self, glass: &GlassOfCab, place: Vec2, out: f32) -> Option<Vec3> {
        let pane = glass.panes.list().get(self.pane)?;
        let bent = glass
            .at(self.pane, place / pane.half * 0.5 + 0.5)
            .map_or(0.0, |(_, out)| out);
        Some(pane.centre + pane.right * place.x + pane.up * place.y + pane.out * (bent + out))
    }

    /// Whether it goes over a place on the glass, in the frame of the model.
    pub fn wipes(&self, glass: &GlassOfCab, place: Vec3) -> bool {
        let Some(pane) = glass.panes.list().get(self.pane) else {
            return false;
        };
        let from = place - pane.centre;
        let flat = Vec2::new(from.dot(pane.right), from.dot(pane.up)) - self.pivot;
        let (angle, reach) = (flat.x.atan2(flat.y), flat.length());
        let [one, other] = self.angles;
        from.dot(pane.out).abs() < pane.bent + 0.1
            && (self.reach[0]..=self.reach[1]).contains(&reach)
            && (one.min(other)..=one.max(other)).contains(&angle)
    }

    /// The line it touches the glass at.
    pub fn blade(&self, glass: &GlassOfCab, along: f32) -> Option<Blade> {
        let way = way(self.angle(along));
        let [from, to] = self
            .reach
            .map(|reach| self.on_glass(glass, self.pivot + way * reach, 0.0));
        Some(Blade { from: from?, to: to? })
    }

    /// The boxes it is drawn with, in the frame of the model: the axle, the arm and the pieces of the blade.
    pub fn boxes(&self, glass: &GlassOfCab, along: f32) -> Vec<Mat4> {
        let Some(pane) = glass.panes.list().get(self.pane) else {
            return Vec::new();
        };
        let way = way(self.angle(along));
        let place = |reach: f32, out: f32| self.on_glass(glass, self.pivot + way * reach, out);
        let bar = |from: Option<Vec3>, to: Option<Vec3>, width: f32, height: f32| {
            let (from, to) = (from?, to?);
            let length = from.distance(to);
            let forward = (to - from).try_normalize()?;
            let side = forward.cross(pane.out).try_normalize()?;
            let axes = Mat3::from_cols(side * width, side.cross(forward) * height, forward * -length);
            Some(Mat4::from_translation((from + to) * 0.5) * Mat4::from_mat3(axes))
        };
        let [near, far] = self.reach;
        let middle = (near + far) * 0.5;
        let mut boxes = vec![
            bar(place(-0.025, 0.02), place(0.025, 0.02), 0.045, 0.05),
            bar(place(0.0, 0.04), place(middle, 0.032), 0.016, 0.012),
            bar(
                place(middle - 0.05, 0.024),
                place(middle + 0.05, 0.024),
                0.022,
                0.02,
            ),
        ];
        let at = |piece: usize| near + (far - near) * piece as f32 / PIECES as f32;
        boxes.extend(
            (0..PIECES).map(|piece| bar(place(at(piece), 0.011), place(at(piece + 1), 0.011), 0.014, 0.02)),
        );
        boxes.into_iter().flatten().collect()
    }
}

/// The instances of the boxes of a wiper. `first`: the number of the first, `cab`: from the frame of the model to the world.
pub fn instances(
    boxes: &[Mat4],
    first: u64,
    model: ModelId,
    cab: DMat4,
) -> impl Iterator<Item = Instance> + '_ {
    boxes.iter().zip(first..).map(move |(own, id)| Instance {
        shadows: false,
        ..Instance::new(id, model, cab * own.as_dmat4())
    })
}

/// Black paint and rubber.
pub fn material() -> MaterialDesc {
    MaterialDesc {
        features: Features::COLOURED,
        colour: Some(Vec4::new(0.03, 0.03, 0.033, 1.0)),
        specular: Some(0.2),
        glossiness: 12.0,
        ..MaterialDesc::default()
    }
}

/// A box of one metre around the middle.
pub fn unit_box(material: MaterialId) -> PreparedModel {
    let (mut vertices, mut indices) = (Vec::new(), Vec::<u32>::new());
    for axis in 0..3 {
        for side in [-1.0, 1.0] {
            let mut normal = DVec3::ZERO;
            normal[axis] = side;
            let mut along = DVec3::ZERO;
            along[(axis + 1) % 3] = 1.0;
            let across = normal.cross(along);
            let first = vertices.len() as u32;
            for (a, b) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
                vertices.push(MeshVertex {
                    position: (normal * 0.5 + along * a + across * b).as_vec3(),
                    normal: normal.as_vec3(),
                    uv: Vec2::ZERO,
                });
            }
            indices.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
        }
    }
    let mut model = PreparedModel::default();
    model.add_mesh(&vertices, &indices, material);
    model
}

#[cfg(test)]
#[path = "arms_tests.rs"]
mod tests;
