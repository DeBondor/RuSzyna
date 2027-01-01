// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lights.cpp (WiperMaskChannels, WiperMaskCab), rendering/common/windscreenwater.cpp in what it asks of the vehicle
//! The glass of the cab the player sits in, or sat in last: what is thrown at it, where its wipers are, and the insects on it.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::glam::{DVec3, Mat4, Vec2, Vec3};
use rsz_core::{End, Frame, VehicleId};
use rsz_model::{Model, Surface};
use rsz_physics::cab::wipers::mask_channel_wiper;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::MeshVertex;
use rsz_render::windscreen::{Blade, Glass as Pane3d, Panes, WetCab};
use rsz_render::{MaterialId, ModelId, PreparedModel, Resources, TextureId};
use rsz_texture::Image;
use rsz_vehicle::own_wipers::has_own;
use rsz_wildlife::glass::{
    BLADES, GlassInsects, MarkKind, Pane as Sheet, Splat, Wiper, meets_insects, splats,
};

use super::Round;
use super::beasts::sky_of;
use super::known::is_wet;
use crate::world::scene::{VehicleModel, VehicleScene, WeatherScene};

/// The width of a cell of the grid of the insects on the glass, metres.
const CELL: f32 = 0.016;
/// The most marks on a pane.
const MOST_MARKS: usize = 1500;
/// The marks are made anew at most so often, seconds.
const ANEW: f32 = 2.0;
/// The same while the wipers go.
const WIPED: f32 = 0.15;
/// Marks lie this far before the glass, metres.
const BEFORE: f32 = 0.004;
/// The most blades the renderer takes.
const MOST_BLADES: usize = 4;
/// Corners of a mark.
const CORNERS: u32 = 7;

/// A corner of a triangle of a pane: its place on the pane, 0 to 1 to the right and up, that in its texture, and how far it is before the
/// plane of the pane.
pub(super) type Corner = (Vec2, Vec2, f32);

/// The glass of a model of a cab.
#[derive(Debug, Default)]
pub struct GlassOfCab {
    /// For the water of the renderer.
    pub panes: Panes,
    /// The triangles of each pane.
    sheets: Vec<Vec<[Corner; 3]>>,
}

impl GlassOfCab {
    /// Finds the glass of a cab whose glass was dressed ([`super::known::dress_glass`]). `mask`: the picture of the field of the wipers of a
    /// material.
    pub fn find(model: &Model, mask: impl Fn(&str) -> Option<TextureId>) -> Self {
        let panes = Panes::find(model, |_, submodel| match &submodel.surface {
            Surface::Material(name) if is_wet(name) => Some(Pane3d { mask: mask(name) }),
            _ => None,
        });
        let mut sheets = vec![Vec::new(); panes.list().len()];
        let glass = |submodel: &rsz_model::Submodel| matches!(&submodel.surface, Surface::Material(name) if is_wet(name));
        for part in model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0)) {
            if !glass(part.submodel) {
                continue;
            }
            let vertices = part.geometry.vertices();
            for corners in part.geometry.indices().as_chunks::<3>().0 {
                let corners = corners.map(|corner| vertices.get(corner as usize));
                let [Some(a), Some(b), Some(c)] = corners else {
                    continue;
                };
                let corners =
                    [a, b, c].map(|vertex| (part.transform.transform_point3(vertex.position), vertex.uv));
                let middle = corners.iter().map(|(place, _)| *place).sum::<Vec3>() / 3.0;
                for (pane, sheet) in panes.list().iter().zip(&mut sheets) {
                    let from = middle - pane.centre;
                    let flat = Vec2::new(from.dot(pane.right), from.dot(pane.up));
                    if from.dot(pane.out).abs() < pane.bent + 0.05 && flat.abs().cmple(pane.half + 0.01).all()
                    {
                        sheet.push(corners.map(|(place, uv)| {
                            let from = place - pane.centre;
                            let flat = Vec2::new(from.dot(pane.right), from.dot(pane.up));
                            (flat / pane.half * 0.5 + 0.5, uv, from.dot(pane.out))
                        }));
                        break;
                    }
                }
            }
        }
        Self { panes, sheets }
    }

    /// The triangles of the panes which look to an end, in the frame of the model.
    pub fn triangles(&self, end: End) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        let ahead = if end == End::Front { 1.0 } else { -1.0 };
        let panes = self.panes.list().iter().zip(&self.sheets);
        panes
            .filter(move |(pane, _)| pane.out.z * ahead > 0.35)
            .flat_map(|(pane, sheet)| {
                sheet.iter().map(|triangle| {
                    triangle.map(|(place, _, out)| {
                        let flat = (place * 2.0 - 1.0) * pane.half;
                        pane.centre + pane.right * flat.x + pane.up * flat.y + pane.out * out
                    })
                })
            })
    }

    /// The triangles of a pane.
    pub(super) fn sheet(&self, pane: usize) -> &[[Corner; 3]] {
        self.sheets.get(pane).map_or(&[], Vec::as_slice)
    }

    /// The place in the texture of a place on a pane, and how far the glass is before the plane there. Nothing where there is no glass.
    pub(super) fn at(&self, pane: usize, place: Vec2) -> Option<(Vec2, f32)> {
        self.sheets.get(pane)?.iter().find_map(|triangle| {
            let [(a, ta, oa), (b, tb, ob), (c, tc, oc)] = *triangle;
            let area = (b - a).perp_dot(c - a);
            if area.abs() < 1e-9 {
                return None;
            }
            let (u, v) = (
                (place - a).perp_dot(c - a) / area,
                (b - a).perp_dot(place - a) / area,
            );
            let within = u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001;
            within.then(|| {
                let out = oa + (ob - oa) * u + (oc - oa) * v;
                (ta + (tb - ta) * u + (tc - ta) * v, out)
            })
        })
    }
}

/// A picture of the field of the wipers as numbers.
fn field_at(image: &Image, uv: Vec2) -> [f32; BLADES] {
    let size = Vec2::new(image.width as f32, image.height as f32);
    let at = (uv - uv.floor()) * size;
    let (column, row) = (
        (at.x as u32).min(image.width.saturating_sub(1)),
        // `v` counts from the bottom
        image.height.saturating_sub(1).saturating_sub(at.y as u32),
    );
    let first = (row as usize * image.width as usize + column as usize) * 4;
    let texel = image.rgba.get(first..first + 4);
    texel.map_or([0.0; BLADES], |texel| {
        std::array::from_fn(|channel| f32::from(texel[channel]) / 255.0)
    })
}

/// What the marks of insects are drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkMaterials {
    /// The dried drops.
    pub drops: MaterialId,
    /// The four pictures of an insect, two by two. Without them it is a blot, too.
    pub pictures: Option<MaterialId>,
}

/// The pictures of the insects on glass and how they stand out of it, as an installation has them.
const PICTURES: [&str; 2] = ["fx/bugs-atlas", "fx/bugs_normalmap"];

impl MarkMaterials {
    /// Makes them. `file`: where the file of a texture is.
    pub fn make(resources: &mut Resources, drops: MaterialId, file: impl Fn(&str) -> Option<String>) -> Self {
        let pictures = file(PICTURES[0]).map(|colour| {
            let mut desc = MaterialDesc {
                // one sees through the wings
                opacity: Some(0.0),
                specular: Some(0.45),
                glossiness: 20.0,
                ..MaterialDesc::default()
            }
            .with(Role::Diffuse, resources.texture(&colour, Role::Diffuse));
            if let Some(relief) = file(PICTURES[1]) {
                desc.features = desc.features | Features::NORMAL;
                desc = desc.with(Role::Normal, resources.texture(&relief, Role::Normal));
            }
            resources.material(desc)
        });
        Self { drops, pictures }
    }
}

/// The marks of the insects on all panes as one model.
pub fn marks_of(
    glass: &GlassOfCab,
    insects: &GlassInsects,
    cab: End,
    mask: Option<&Image>,
    materials: MarkMaterials,
) -> PreparedModel {
    // the blots, and the pictures
    let mut made = [(Vec::new(), Vec::new()), (Vec::new(), Vec::new())];
    for (number, pane) in glass.panes.list().iter().enumerate() {
        let field = |x: f32, y: f32| {
            let uv = glass.at(number, Vec2::new(x, y));
            match (uv, mask.filter(|_| pane.mask.is_some())) {
                (Some((uv, _)), Some(mask)) => field_at(mask, uv),
                _ => [0.0; BLADES],
            }
        };
        let sheet = Sheet {
            end: Some(if pane.out.z >= 0.0 { End::Front } else { End::Rear }),
            facing: f64::from(pane.out.z.abs()),
            grid: (pane.half.max_element() * 2.0 / CELL).clamp(1.0, 200.0),
            mask: &field,
        };
        let mut found = Vec::new();
        splats(insects, cab, &sheet, MOST_MARKS, &mut found);
        for splat in found {
            let centre = Vec2::from(splat.center);
            let Some((_, out)) = glass.at(number, centre) else {
                continue;
            };
            let flat = (centre * 2.0 - 1.0) * pane.half;
            let place = pane.centre + pane.right * flat.x + pane.up * flat.y + pane.out * (BEFORE + out);
            let half = splat.size * pane.half.x;
            let axes = [pane.right, pane.up, pane.out];
            let [(blots, blot_corners), (pictures, picture_corners)] = &mut made;
            if splat.kind == MarkKind::Speck || materials.pictures.is_none() {
                let half = half * splat.fresh.sqrt();
                blot(&splat, place, axes, half, blots, blot_corners);
            } else {
                picture(&splat, place, axes, half, pictures, picture_corners);
            }
        }
    }
    let mut model = PreparedModel::default();
    let materials = [Some(materials.drops), materials.pictures];
    for ((vertices, indices), material) in made.iter().zip(materials) {
        if let Some(material) = material.filter(|_| !indices.is_empty()) {
            model.add_mesh(vertices, indices, material);
        }
    }
    model
}

/// An insect as one of the four pictures.
fn picture(
    splat: &Splat,
    place: Vec3,
    [right, up, out]: [Vec3; 3],
    half: f32,
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
) {
    let half = half * (0.7 + 0.3 * splat.fresh.clamp(0.0, 1.0));
    let tile = Vec2::new(f32::from(splat.picture & 1), f32::from(splat.picture >> 1 & 1)) * 0.5;
    let turn = Vec2::from_angle(splat.angle);
    let first = vertices.len() as u32;
    for corner in [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y] {
        let mut at = (corner * 2.0 - 1.0) * half * Vec2::new(1.0, splat.shape.clamp(0.3, 3.0));
        if splat.mirrored {
            at.x = -at.x;
        }
        let at = turn.rotate(at);
        vertices.push(MeshVertex {
            position: place + right * at.x + up * at.y,
            normal: out,
            uv: tile + corner * 0.5,
        });
    }
    // seen from both sides
    indices.extend([0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2].map(|corner| first + corner));
}

/// A blot with a ragged edge, a little different for each of the four pictures of a mark.
fn blot(
    splat: &Splat,
    place: Vec3,
    [right, up, out]: [Vec3; 3],
    half: f32,
    vertices: &mut Vec<MeshVertex>,
    indices: &mut Vec<u32>,
) {
    // the marks of the cells are wider than the insect in the middle of them
    let half = half * if splat.kind == MarkKind::Speck { 0.25 } else { 0.45 };
    let first = vertices.len() as u32;
    let mut add = |at: Vec2| {
        vertices.push(MeshVertex {
            position: place + right * at.x + up * at.y,
            normal: out,
            uv: Vec2::ZERO,
        });
    };
    add(Vec2::ZERO);
    let turn = Vec2::from_angle(splat.angle);
    for corner in 0..CORNERS {
        let angle = corner as f32 / CORNERS as f32 * std::f32::consts::TAU;
        let ragged = (corner * 5 + u32::from(splat.picture) * 3) % 7;
        let radius = half * (0.55 + 0.09 * ragged as f32);
        let mut at = Vec2::from_angle(angle) * radius * Vec2::new(1.0, splat.shape.clamp(0.3, 3.0));
        if splat.mirrored {
            at.x = -at.x;
        }
        add(turn.rotate(at));
    }
    for corner in 0..CORNERS {
        let (a, b) = (first + 1 + corner, first + 1 + (corner + 1) % CORNERS);
        // seen from both sides
        indices.extend([first, a, b, first, b, a]);
    }
}

/// The glass the player looks through or looked through last.
#[derive(Debug, Default)]
pub struct Glass {
    /// The vehicle and its cab: the model and its number.
    cab: Option<(VehicleId, VehicleModel, u8)>,
    /// The models of the cab and of the body.
    models: [Option<ModelId>; 2],
    insects: GlassInsects,
    blades: Vec<Blade>,
    /// The cab has wipers.
    has_wipers: bool,
    wet: Option<Wet>,
    /// When the marks were made, and of how many insects.
    since: f32,
    made_of: f64,
    marks: Option<ModelId>,
}

/// What the weather and the train do to it now.
#[derive(Clone, Copy, Debug)]
struct Wet {
    transform: rsz_core::glam::DMat4,
    velocity: Vec3,
    temperature: f32,
    warmth: f32,
    shelter: f32,
    frost: f32,
    breath: f32,
    wipers: [Option<f32>; 4],
}

/// How much warmer than the air the glass of a heated cab is, degrees.
const HEATED: f32 = 3.0;

/// The glass of a cab in the cold: how much warmer it is than the air, its frost, and the breath on it, 0 to 1. Both only in a cab nobody has
/// switched on.
fn cold(temperature: f32, heated: bool, manned: bool) -> (f32, f32, f32) {
    let warmth = if heated { HEATED } else { 0.0 };
    let glass = temperature + warmth;
    let frost = if heated {
        0.0
    } else {
        ((-1.0 - glass) / 7.0).clamp(0.0, 1.0)
    };
    // the warm air of the heating is blown at the glass, or nobody could drive in winter
    let breath = if manned && !heated {
        ((8.0 - glass) / 20.0).clamp(0.0, 0.4)
    } else {
        0.0
    };
    (warmth, frost, breath)
}

impl Glass {
    /// Goes on to a scene. True: the marks of the insects are to be made anew.
    pub(super) fn update(&mut self, round: &Round<'_>, sheltered: impl Fn(&VehicleScene) -> f32) -> bool {
        self.has_wipers = false;
        let riding = match round.scene.player.map(|player| player.frame) {
            Some(Frame::Vehicle(id)) => round.scene.vehicle(id),
            _ => None,
        };
        let sits = riding.and_then(|vehicle| Some((vehicle, round.trains.cab_at(vehicle, round.eye)?)));
        if let Some((vehicle, (which, number))) = sits
            && self.cab != Some((vehicle.id, which, number))
        {
            if self.cab.map(|cab| cab.0) != Some(vehicle.id) {
                self.insects = GlassInsects::new();
            }
            self.cab = Some((vehicle.id, which, number));
            (self.marks, self.made_of, self.since) = (None, 0.0, ANEW);
        }
        self.wet = None;
        let known = self.cab.and_then(|cab| Some((round.scene.vehicle(cab.0)?, cab)));
        let Some((vehicle, (_, which, number))) = known else {
            self.cab = None;
            return false;
        };
        let pose = vehicle.motion.pose;
        if pose.position.distance(round.eye) > 200.0 {
            return false;
        }
        self.models = [which, VehicleModel::Main].map(|which| round.trains.model_of(vehicle, which));
        let end = if number == 2 { End::Rear } else { End::Front };
        let weather = &round.scene.weather;
        let along = vehicle.motion.velocity.dot(pose.rotation * DVec3::Z);
        self.insects
            .drive(meets_insects(&sky_of(weather)), along, f64::from(round.dt));
        let channels = channels(vehicle, end);
        let wipers: Vec<Wiper> = vehicle
            .works
            .wipers
            .iter()
            .map(|(place, back)| Wiper {
                place: f64::from(*place),
                back: *back,
            })
            .collect();
        self.insects.wipe(round.scene.time, Some(end), &wipers, channels);
        self.find_blades(round, vehicle);
        self.has_wipers = self.find_own(round, vehicle, end);
        // a driver without wipers would soon see nothing of the track, so nothing falls on his glass, as in the original
        let is_bare = !self.has_wipers && has_driver(vehicle, end);
        let shelter = if is_bare { 1.0 } else { sheltered(vehicle) };
        self.wet = Some(wet(vehicle, weather, channels, riding.is_some(), shelter));
        self.since += round.dt;
        let met = self.insects.met()[end];
        let changed = (met - self.made_of).abs() > (self.made_of * 0.02).max(1.0) || met < self.made_of;
        let wiped = met > 0.0 && wipers.iter().any(|wiper| wiper.place > 0.0);
        // what a blade goes over is gone at once
        if self.since < if wiped { WIPED } else { ANEW } || !(changed || wiped) {
            return false;
        }
        (self.since, self.made_of) = (0.0, met);
        met > 0.0 || self.marks.take().is_some()
    }

    fn find_blades(&mut self, round: &Round<'_>, vehicle: &VehicleScene) {
        self.blades.clear();
        let Some(model) = round.trains.model_of(vehicle, VehicleModel::Main) else {
            return;
        };
        let (Some(known), Some(info)) = (round.known.get(&model), round.infos.get(&model)) else {
            return;
        };
        if known.blades.is_empty() {
            return;
        }
        let pose = round.trains.pose_of(vehicle, VehicleModel::Main);
        let rest;
        let pose: &[Mat4] = match pose {
            Some(pose) => pose,
            None => {
                rest = info.tree.rest_transforms();
                &rest
            }
        };
        self.blades.extend(known.blades.iter().filter_map(|line| {
            let place = pose.get(line.submodel.index())?;
            let [from, to] = line.ends.map(|end| place.transform_point3(end));
            Some(Blade { from, to })
        }));
    }

    /// The blades of the wipers which are in the models of a vehicle whose definition names none. Gives whether the cab at an end has any.
    fn find_own(&mut self, round: &Round<'_>, vehicle: &VehicleScene, end: End) -> bool {
        if !has_own(&vehicle.kind.def) {
            return !vehicle.kind.def.mmd.models.wipers.is_empty();
        }
        let known = self
            .models
            .iter()
            .flatten()
            .filter_map(|model| round.known.get(model));
        let Some(found) = known.filter_map(|known| known.wipers.as_ref()).next() else {
            // the models are being read
            return false;
        };
        let along = |end: End| {
            vehicle
                .works
                .wipers
                .get(end.index())
                .map_or(0.0, |(along, _)| *along)
        };
        // the renderer takes four: those of the cab first
        for end in [end, end.other()] {
            let lines = found.at(end).map(|wiper| wiper.blade(along(end)));
            self.blades.extend(lines.map(|[from, to]| Blade { from, to }));
        }
        self.blades.truncate(MOST_BLADES);
        found.at(end).next().is_some()
    }

    /// The cab whose glass it is has wipers.
    pub fn has_wipers(&self) -> bool {
        self.has_wipers
    }

    /// The vehicle whose glass it is.
    pub fn vehicle(&self) -> Option<VehicleId> {
        self.cab.map(|cab| cab.0)
    }

    /// The model with the glass: that of the cab, or of the body where the cab has none.
    pub fn model(&self, glass: &HashMap<ModelId, Arc<GlassOfCab>>) -> Option<ModelId> {
        self.models
            .into_iter()
            .flatten()
            .find(|model| glass.get(model).is_some_and(|glass| !glass.panes.is_empty()))
    }

    /// What is on the glass, for making the marks on another thread.
    pub fn insects(&self) -> (GlassInsects, End) {
        let end = match self.cab {
            Some((_, _, 2)) => End::Rear,
            _ => End::Front,
        };
        (self.insects.clone(), end)
    }

    /// The marks are there.
    pub fn set_marks(&mut self, model: ModelId) {
        self.marks = Some(model);
    }

    /// The model of the marks and where it is.
    pub fn marks(&self) -> Option<(ModelId, rsz_core::glam::DMat4)> {
        Some((self.marks?, self.wet?.transform))
    }

    /// The input of the renderer, with the glass of its cab.
    pub fn input<'g>(&'g self, glass: Option<&'g Arc<GlassOfCab>>) -> Option<WetCab<'g>> {
        let (wet, glass) = (self.wet?, glass?);
        Some(WetCab {
            velocity: wet.velocity,
            temperature: wet.temperature,
            warmth: wet.warmth,
            shelter: wet.shelter,
            dirt: 0.0,
            frost: wet.frost,
            breath: wet.breath,
            wipers: wet.wipers,
            blades: &self.blades,
            ..WetCab::new(wet.transform, &glass.panes)
        })
    }
}

/// Whether an end of a vehicle has a cab somebody drives from.
fn has_driver(vehicle: &VehicleScene, end: End) -> bool {
    let cabs = &vehicle.kind.def.mmd.cabs;
    let cab = if end == End::Rear { &cabs.rear } else { &cabs.front };
    cab.as_ref().is_some_and(|cab| cab.eyes().is_some())
}

/// The wipers the channels of the masks follow in the cab at an end.
fn channels(vehicle: &VehicleScene, end: End) -> [Option<usize>; BLADES] {
    let cab = if end == End::Rear { -1 } else { 1 };
    let config = &vehicle.kind.def.fiz.wipers;
    let count = vehicle.works.wipers.len();
    std::array::from_fn(|channel| mask_channel_wiper(channel, count, cab, config.cab_wipers))
}

fn wet(
    vehicle: &VehicleScene,
    weather: &WeatherScene,
    channels: [Option<usize>; BLADES],
    manned: bool,
    shelter: f32,
) -> Wet {
    let heated = vehicle.works.driven_from != 0;
    let (warmth, frost, breath) = cold(weather.temperature, heated, manned);
    let place = |channel: Option<usize>| Some(vehicle.works.wipers.get(channel?)?.0);
    Wet {
        transform: vehicle.motion.pose.matrix(),
        velocity: vehicle.motion.velocity.as_vec3(),
        temperature: weather.temperature,
        warmth,
        shelter,
        frost,
        breath,
        wipers: channels.map(place),
    }
}

#[cfg(test)]
mod tests {
    use rsz_wildlife::glass::Pane;

    use super::*;

    #[test]
    fn frost_grows_in_a_cold_cab_only() {
        let (warmth, frost, breath) = cold(-12.0, false, false);
        assert_eq!((warmth, frost, breath), (0.0, 1.0, 0.0));
        assert!(cold(-12.0, false, true).2 > 0.2);
        assert_eq!(cold(-12.0, true, true), (HEATED, 0.0, 0.0));
        assert_eq!(cold(20.0, true, true), (HEATED, 0.0, 0.0));
    }

    #[test]
    fn insects_leave_blots_before_the_glass() {
        let mut insects = GlassInsects::new();
        insects.drive(true, 40.0, 3600.0);
        let mut found = Vec::new();
        let mask = |_: f32, _: f32| [0.0; BLADES];
        let pane = Pane {
            end: Some(End::Front),
            facing: 1.0,
            grid: 20.0,
            mask: &mask,
        };
        splats(&insects, End::Front, &pane, 50, &mut found);
        assert!(!found.is_empty());
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        blot(
            &found[0],
            Vec3::Z,
            [Vec3::X, Vec3::Y, Vec3::Z],
            0.01,
            &mut vertices,
            &mut indices,
        );
        assert_eq!((vertices.len(), indices.len()), (8, 42));
        assert!(
            vertices
                .iter()
                .all(|vertex| vertex.position.distance(Vec3::Z) < 0.02)
        );
    }

    #[test]
    fn an_insect_has_its_own_quarter_of_the_pictures() {
        let splat = |picture: u8, mirrored: bool| Splat {
            kind: MarkKind::Insect,
            center: [0.5; 2],
            size: 0.02,
            shape: 1.0,
            angle: 0.7,
            mirrored,
            picture,
            tone: 1.0,
            fresh: 1.0,
        };
        for (number, low) in [(0, [0.0, 0.0]), (1, [0.5, 0.0]), (2, [0.0, 0.5]), (3, [0.5, 0.5])] {
            for mirrored in [false, true] {
                let (mut vertices, mut indices) = (Vec::new(), Vec::new());
                let axes = [Vec3::X, Vec3::Y, Vec3::Z];
                picture(
                    &splat(number, mirrored),
                    Vec3::Z,
                    axes,
                    0.01,
                    &mut vertices,
                    &mut indices,
                );
                assert_eq!((vertices.len(), indices.len()), (4, 12));
                let uv = |index: usize| vertices[index].uv;
                assert_eq!((uv(0), uv(2)), (Vec2::from(low), Vec2::from(low) + 0.5));
                // as wide as it is told to be, and turned over when it is mirrored
                let (along, across) = (
                    vertices[1].position - vertices[0].position,
                    vertices[3].position - vertices[0].position,
                );
                assert!((along.length() - 0.02).abs() < 1e-6, "{along}");
                assert_eq!(along.cross(across).z < 0.0, mirrored);
            }
        }
    }

    #[test]
    fn the_field_of_the_wipers_is_read_from_the_bottom() {
        let image = Image {
            width: 1,
            height: 2,
            rgba: vec![255, 0, 0, 0, 0, 0, 0, 255],
        };
        assert_eq!(field_at(&image, Vec2::new(0.5, 0.9))[0], 1.0);
        assert_eq!(field_at(&image, Vec2::new(0.5, 0.1))[3], 1.0);
    }
}
