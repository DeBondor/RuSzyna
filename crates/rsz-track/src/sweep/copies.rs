// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Sweep.cpp (lay_out, slices, create_shapes)
//! The copies of a model laid along a curve, as triangles.

use std::sync::Arc;

use rsz_core::glam::{DMat3, DMat4, DVec3, Vec2, Vec3};
use rsz_model::{Model, Skin, SubmodelId, Surface};
use rsz_text::{Diagnostics, Files, Location, Severity};

use super::curve::{Sweep, SweepFrame, in_plan};
use super::definition::{HeightAnchor, SideAnchor, SweepDefinition};
use super::template::{FindModel, items};

/// Copies beyond this many corners are left out.
const MOST_CORNERS: usize = 4_000_000;
/// Metres of the model the faces of a bent copy are cut into.
const SLICE: f64 = 1.0;
/// The most slices of one face. The original has no such limit.
const MOST_SLICES: i64 = 100_000;
/// How near to the side facing the curve the top of the edge is looked for, metres.
const EDGE_BAND: f64 = 0.3;

/// What some triangles are covered with.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepLook {
    /// The material of the submodel.
    pub surface: Surface,
    /// The skin of the model, where the surface asks for one and there is any.
    pub skin: Option<Arc<str>>,
    /// The colour in the shade.
    pub ambient: Vec3,
    /// The colour in the light.
    pub diffuse: Vec3,
    /// The colour of the highlights.
    pub specular: Vec3,
}

/// A corner of a triangle of what is laid along a curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepVertex {
    /// In the world.
    pub position: DVec3,
    /// The unit normal.
    pub normal: Vec3,
    /// The place in the texture.
    pub uv: Vec2,
}

/// Triangles of one look, every three corners one.
#[derive(Clone, Debug, PartialEq)]
pub struct SweepShape {
    /// What they are covered with.
    pub look: SweepLook,
    /// Their corners.
    pub vertices: Vec<SweepVertex>,
}

/// A model of what is laid.
struct Laid {
    parts: Vec<SweepShape>,
    origin: DVec3,
    low: DVec3,
    high: DVec3,
    bent: bool,
}

/// The models and the box around what counts of them, along, across and up.
pub(super) struct Layout {
    models: Vec<Laid>,
    pub low: DVec3,
    pub high: DVec3,
    pub shift: DVec3,
}

/// The triangles of a submodel in the space of what is laid.
fn part(model: &Model, id: SubmodelId, transform: DMat4, skin: Option<&Arc<str>>) -> Option<SweepShape> {
    // the nearest level of detail only, the others would be drawn over it
    let is_nearest = model.get(id)?.min_distance_squared <= 0.0;
    is_nearest.then(|| submodel_shape(model, id, transform, skin))?
}

/// The triangles of a submodel moved by a transform, whatever distance it is seen from.
pub(crate) fn submodel_shape(
    model: &Model,
    id: SubmodelId,
    transform: DMat4,
    skin: Option<&Arc<str>>,
) -> Option<SweepShape> {
    let submodel = model.get(id)?;
    let geometry = submodel.geometry()?;
    if geometry.indices().is_empty() {
        return None;
    }
    let normals = DMat3::from_mat4(transform).inverse().transpose();
    let vertices = (geometry.indices().iter())
        .filter_map(|index| geometry.vertices().get(*index as usize))
        .map(|vertex| {
            let normal = (normals * vertex.normal.as_dvec3()).try_normalize();
            SweepVertex {
                position: transform.transform_point3(vertex.position.as_dvec3()),
                normal: normal.map_or(vertex.normal, |normal| normal.as_vec3()),
                uv: vertex.uv,
            }
        })
        .collect();
    let (surface, skin) = match (&submodel.surface, skin) {
        (Surface::Skin(own), skin) => {
            // without a skin there is nothing on any of them, so they are drawn together
            let own = skin.map_or(Skin::numbered(1), |_| Some(*own));
            (own.map_or(Surface::Colour, Surface::Skin), skin.cloned())
        }
        (surface, _) => (surface.clone(), None),
    };
    Some(SweepShape {
        look: SweepLook {
            surface,
            skin,
            ambient: submodel.ambient,
            diffuse: submodel.diffuse,
            specular: submodel.specular,
        },
        vertices,
    })
}

/// The triangles of a model, without the parts lit at night: the glow and the pools of light on the ground.
fn parts(model: &Model, transform: DMat4, skin: Option<&Arc<str>>) -> Vec<SweepShape> {
    let lit = [0, 1, 2, 3, 4, 5, 6, 7].map(|number| model.find(&format!("Light_On{number:02}")));
    let mut waiting: Vec<(SubmodelId, DMat4)> =
        model.roots().iter().rev().map(|id| (*id, transform)).collect();
    let mut result = Vec::new();
    while let Some((id, above)) = waiting.pop() {
        if lit.contains(&Some(id)) {
            continue;
        }
        let Some(submodel) = model.get(id) else {
            continue;
        };
        let own = above * submodel.transform.as_dmat4();
        result.extend(part(model, id, own, skin));
        waiting.extend(submodel.children().iter().rev().map(|child| (*child, own)));
    }
    result
}

fn box_of(definition: &SweepDefinition, parts: &[SweepShape]) -> (DVec3, DVec3) {
    let corners = parts.iter().flat_map(|part| &part.vertices);
    corners.fold(
        (DVec3::splat(f64::MAX), DVec3::splat(-f64::MAX)),
        |(low, high), vertex| {
            let local = definition.axes(vertex.position);
            (low.min(local), high.max(local))
        },
    )
}

/// The box around some models.
fn around<'m>(models: impl Iterator<Item = &'m Laid>) -> (DVec3, DVec3) {
    models.fold(
        (DVec3::splat(f64::MAX), DVec3::splat(-f64::MAX)),
        |(low, high), model| (low.min(model.low), high.max(model.high)),
    )
}

impl Layout {
    fn new(definition: &SweepDefinition, models: Vec<Laid>) -> Option<Self> {
        if models.is_empty() {
            return None;
        }
        let mut models = models;
        let (mut low, mut high) = around(models.iter());
        // the long ones bend, the others stand at their places
        let single = models.len() == 1;
        for model in &mut models {
            let long = model.high.x - model.low.x >= 0.5 * (high.x - low.x);
            model.bent = definition.bend && (single || long);
        }
        if models.iter().any(|model| model.bent) {
            (low, high) = around(models.iter().filter(|model| model.bent));
        }
        let (near, far) = if definition.lateral >= 0.0 {
            (low.y, high.y)
        } else {
            (high.y, low.y)
        };
        let edge = || {
            let counted = models.iter().filter(|model| model.bent || !definition.bend);
            let corners = counted
                .flat_map(|model| &model.parts)
                .flat_map(|part| &part.vertices);
            let locals = corners.map(|vertex| definition.axes(vertex.position));
            locals
                .filter(|local| (local.y - near).abs() <= EDGE_BAND)
                .map(|local| local.z)
                .reduce(f64::max)
                .unwrap_or(high.z)
        };
        let point = definition.axes(definition.scale * definition.point);
        let aside = match definition.side_anchor {
            SideAnchor::Origin => 0.0,
            SideAnchor::Near => -near,
            SideAnchor::Far => -far,
            SideAnchor::Centre => -0.5 * (low.y + high.y),
            SideAnchor::Point => -point.y,
        };
        let up = match definition.height_anchor {
            HeightAnchor::Origin => 0.0,
            HeightAnchor::Bottom => -low.z,
            HeightAnchor::Top => -high.z,
            HeightAnchor::Edge => -edge(),
            HeightAnchor::Point => -point.z,
        };
        Some(Self {
            models,
            low,
            high,
            shift: DVec3::new(0.0, aside, up),
        })
    }

    fn corners(&self) -> usize {
        let parts = self.models.iter().flat_map(|model| &model.parts);
        parts.map(|part| part.vertices.len()).sum()
    }
}

fn blend(a: &SweepVertex, b: &SweepVertex, share: f64) -> SweepVertex {
    let normal = a.normal.lerp(b.normal, share as f32);
    SweepVertex {
        position: a.position * (1.0 - share) + b.position * share,
        normal: if normal.length() > 1e-6 {
            normal.normalize()
        } else {
            a.normal
        },
        uv: a.uv.lerp(b.uv, share as f32),
    }
}

/// The part of a polygon on one side of a cut across the model: with `side` 1 what is beyond it, with -1 what is before it.
fn clip(
    polygon: &[SweepVertex],
    along: &dyn Fn(&SweepVertex) -> f64,
    cut: f64,
    side: f64,
    result: &mut Vec<SweepVertex>,
) {
    result.clear();
    for (index, current) in polygon.iter().enumerate() {
        let next = &polygon[(index + 1) % polygon.len()];
        let (a, b) = (side * (along(current) - cut), side * (along(next) - cut));
        if a >= 0.0 {
            result.push(*current);
        }
        if (a >= 0.0) != (b >= 0.0) {
            result.push(blend(current, next, a / (a - b)));
        }
    }
}

/// Triangles cut across the model, so that a long face bends with the curve and doesn't span it straight.
fn sliced(vertices: &[SweepVertex], along: &dyn Fn(&SweepVertex) -> f64, low: f64) -> Vec<SweepVertex> {
    let mut result = Vec::with_capacity(vertices.len());
    let (mut beyond, mut within) = (Vec::new(), Vec::new());
    for triangle in vertices.as_chunks::<3>().0 {
        let at = [0, 1, 2].map(|corner| along(&triangle[corner]));
        let first = ((at[0].min(at[1]).min(at[2]) - low) / SLICE).floor() as i64;
        let last = (((at[0].max(at[1]).max(at[2]) - low) / SLICE).ceil() as i64).saturating_sub(1);
        if last <= first || last.saturating_sub(first) > MOST_SLICES || result.len() > MOST_CORNERS {
            result.extend(triangle);
            continue;
        }
        for slice in first..=last {
            let from = low + slice as f64 * SLICE;
            clip(triangle, along, from, 1.0, &mut beyond);
            clip(
                &beyond,
                along,
                low + (slice + 1) as f64 * SLICE,
                -1.0,
                &mut within,
            );
            for index in 1..within.len().saturating_sub(1) {
                result.extend([within[0], within[index], within[index + 1]]);
            }
        }
    }
    result
}

/// Where a model of a copy goes.
struct Copy {
    /// Where the copy starts.
    base: f64,
    /// Where the copies start in the model.
    low: f64,
    /// Of the length of the copy.
    scale: f64,
    shift: DVec3,
    /// The place of a model which doesn't bend, and the origin of it, along it. Nothing for one which does.
    stand: Option<(SweepFrame, f64)>,
}

fn upright(at: SweepFrame) -> SweepFrame {
    let forward = in_plan(at.forward);
    SweepFrame {
        forward,
        left: DVec3::new(-forward.z, 0.0, forward.x),
        up: DVec3::Y,
        ..at
    }
}

impl Sweep {
    /// The models of the sweep laid out. None: there is nothing to lay.
    pub(super) fn lay_out(
        &self,
        find: &FindModel<'_>,
        files: &dyn Files,
        at: &Location,
        diagnostics: &Diagnostics,
    ) -> Option<Layout> {
        let own = &self.definition;
        let scale = DMat4::from_scale(own.scale);
        let laid = items(own, find, files, at, diagnostics)
            .into_iter()
            .filter_map(|item| {
                let transform = scale * item.transform;
                let parts = parts(&item.model, transform, item.skin.as_ref());
                let (low, high) = box_of(own, &parts);
                (!parts.is_empty()).then_some(Laid {
                    parts,
                    origin: transform.w_axis.truncate(),
                    low,
                    high,
                    bent: false,
                })
            })
            .collect();
        Layout::new(own, laid)
    }

    /// The copies as triangles, one shape for each look. `find` finds the models, `files` the templates. `name` and `at` tell which
    /// sweep it is in the messages.
    pub fn shapes(
        &self,
        find: &FindModel<'_>,
        files: &dyn Files,
        (name, at): (&str, &Location),
        diagnostics: &Diagnostics,
    ) -> Vec<SweepShape> {
        if !self.has_curve() {
            return Vec::new();
        }
        let own = &self.definition;
        let Some(mut layout) = self.lay_out(find, files, at, diagnostics) else {
            return Vec::new();
        };
        let low = layout.low.x;
        let length = layout.high.x - low;
        let [from, to] = self.range().map(|station| self.distance_at(station));
        let stretch = to - from;
        // written so that broken numbers make nothing
        if !(length >= 1e-3 && stretch >= 1e-3 && length.is_finite() && stretch.is_finite()) {
            return Vec::new();
        }
        for model in layout.models.iter_mut().filter(|model| model.bent) {
            for part in &mut model.parts {
                let along = |vertex: &SweepVertex| own.axes(vertex.position).x;
                part.vertices = sliced(&part.vertices, &along, low);
            }
        }
        let step = if own.step > 0.01 { own.step } else { length };
        // end to end they fill the stretch, each squeezed or stretched a bit; repeated ones go at even steps
        let (copies, spacing, scale) = if own.bend {
            let copies = (stretch / step).round().max(1.0);
            (copies, stretch / copies, stretch / copies / length)
        } else {
            ((stretch / step + 1e-6).floor() + 1.0, step, 1.0)
        };
        let most = (MOST_CORNERS / layout.corners().max(1)).max(1);
        if copies > most as f64 {
            let model = &own.model;
            let message = format!(
                "Bad sweep: \"{name}\" would make {copies} copies of \"{model}\", only {most} are made"
            );
            diagnostics.report(Severity::Error, at.clone(), message);
        }
        let mut shapes: Vec<SweepShape> = Vec::new();
        for copy in 0..(copies as usize).min(most) {
            let base = from + spacing * copy as f64;
            for model in &layout.models {
                // one which doesn't bend stands upright at the place of its origin along the curve
                let anchor = own.axes(model.origin).x + layout.shift.x;
                let stand = (!model.bent).then(|| {
                    let at = if own.bend {
                        base + (anchor - low) * scale
                    } else {
                        base
                    };
                    let along = if own.bend { anchor } else { 0.0 };
                    (upright(self.frame_at(self.station_at(at))), along)
                });
                let copy = Copy {
                    base,
                    low,
                    scale,
                    shift: layout.shift,
                    stand,
                };
                self.place(model, &copy, &mut shapes);
            }
        }
        shapes.retain(|shape| !shape.vertices.is_empty());
        shapes
    }

    fn place(&self, model: &Laid, copy: &Copy, shapes: &mut Vec<SweepShape>) {
        for part in &model.parts {
            let found = shapes.iter().position(|shape| shape.look == part.look);
            let index = found.unwrap_or_else(|| {
                shapes.push(SweepShape {
                    look: part.look.clone(),
                    vertices: Vec::new(),
                });
                shapes.len() - 1
            });
            let vertices = &mut shapes[index].vertices;
            let first = vertices.len();
            vertices.extend(part.vertices.iter().map(|vertex| self.placed(copy, vertex)));
            if self.definition.mirror {
                // a mirror image turns the triangles inside out
                for triangle in vertices[first..].as_chunks_mut::<3>().0 {
                    triangle.swap(1, 2);
                }
            }
        }
    }

    /// A corner of the model in its place. Heights are given from the head of the rail on the side of the copies.
    fn placed(&self, copy: &Copy, vertex: &SweepVertex) -> SweepVertex {
        let own = &self.definition;
        let local = own.axes(vertex.position) + copy.shift;
        let direction = own.axes(vertex.normal.as_dvec3());
        let (at, along) = match &copy.stand {
            Some((stand, anchor)) => (*stand, local.x - anchor),
            None => {
                let distance = copy.base + (local.x - copy.low) * copy.scale;
                (self.frame_at(self.station_at(distance)), 0.0)
            }
        };
        let aside = local.y + own.lateral + self.setback(&at.gauge);
        let lifted = DVec3::Y * (own.height + self.rise(&at));
        let normal = at.forward * direction.x + at.left * direction.y + at.up * direction.z;
        SweepVertex {
            position: at.position + at.forward * along + at.left * aside + at.up * local.z + lifted,
            normal: normal.normalize_or(DVec3::Y).as_vec3(),
            uv: vertex.uv,
        }
    }
}
