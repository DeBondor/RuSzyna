// SPDX-License-Identifier: MPL-2.0
//! The ground, the tracks and the wires as models for the card, made on other threads square by square.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rsz_core::TrackId;
use rsz_core::glam::{DMat4, DVec3, Vec3};
use rsz_render::frame::{Instance, Wire};
use rsz_render::mesh::MeshVertex;
use rsz_render::{MaterialId, ModelId, PreparedModel};
use rsz_scenery::{Name, TrackKind, Traction, Way, WireMaterial};
use rsz_track::Network;
use rsz_track::mesh::{Mesher, Part, Piece, RailProfile, wire_lines};

use crate::content::Content;
use crate::content::ground::Square;

/// The side of the squares of tracks, wires and models, metres.
pub const CELL: f64 = 400.0;
/// Rails are models up to this distance from their square, and lines beyond it, metres.
pub const STEEL: f64 = 350.0;
/// The lines of the rails begin at this distance from the camera, metres. The models still overlap it.
const LINES_FROM: f32 = 420.0;
/// A line of a rail is made of pieces of this length, metres.
const LINE_STEP: f64 = 25.0;

/// A square of tracks, wires and models.
pub type Cell = (i32, i32);

/// The square a place is in.
pub fn cell_of(place: DVec3) -> Cell {
    ((place.x / CELL).floor() as i32, (place.z / CELL).floor() as i32)
}

/// How far a place is from a square seen from above, metres; 0 in it.
pub fn distance_to(corner: (f64, f64), side: f64, place: DVec3) -> f64 {
    let away = |low: f64, value: f64| (low - value).max(value - low - side).max(0.0);
    away(corner.0, place.x).hypot(away(corner.1, place.z))
}

/// The same for a [`Cell`].
pub fn cell_distance(cell: Cell, place: DVec3) -> f64 {
    distance_to((f64::from(cell.0) * CELL, f64::from(cell.1) * CELL), CELL, place)
}

/// A model of a part of the ground.
pub struct GroundPart {
    /// Its triangles.
    pub model: PreparedModel,
    /// What they are counted from.
    pub origin: DVec3,
    /// It is seen from here on, metres.
    pub nearest: f32,
    /// Up to here.
    pub farthest: f32,
}

/// A square of the ground, and whether it is the finer one for places nearby.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Plot {
    /// The square of a kilometre.
    pub square: Square,
    /// Only where the ground is given as heights.
    pub fine: bool,
}

/// Makes the models of a square of the ground: one for each range it is seen in.
pub fn ground_parts(content: &Content, materials: &[MaterialId], plot: Plot) -> Vec<GroundPart> {
    let mut parts: BTreeMap<(u32, u32), GroundPart> = BTreeMap::new();
    let meshes = if plot.fine {
        content.ground.read_fine(plot.square)
    } else {
        content.ground.read(plot.square)
    };
    for mesh in meshes {
        let (Some(surface), Some(material)) = (
            content.ground.surfaces.get(mesh.surface as usize),
            materials.get(mesh.surface as usize),
        ) else {
            continue;
        };
        let part = parts
            .entry((surface.nearest.to_bits(), surface.farthest.to_bits()))
            .or_insert_with(|| GroundPart {
                model: PreparedModel::default(),
                origin: mesh.origin,
                nearest: surface.nearest,
                farthest: surface.farthest,
            });
        part.model.add_mesh(&mesh.vertices, &mesh.indices, *material);
    }
    parts.into_values().collect()
}

/// An instance of something which was made in the coordinates of its place.
pub fn placed(model: ModelId, origin: DVec3, shadows: bool) -> Instance {
    Instance {
        shadows,
        ..Instance::new(0, model, DMat4::from_translation(origin))
    }
}

/// The tracks and wires of the squares.
#[derive(Default)]
pub struct Lines {
    /// The tracks by the squares of their middles.
    pub tracks: HashMap<Cell, Vec<TrackId>>,
    /// The spans of the overhead wire, by their places in [`Content::wires`].
    pub wires: HashMap<Cell, Vec<u32>>,
}

impl Lines {
    /// Sorts the tracks and wires of a scenery.
    pub fn new(content: &Content) -> Self {
        let mut lines = Self::default();
        for (number, track) in content.network.tracks().iter().enumerate() {
            let seen = track.look.is_some() || track.sleepers.is_some();
            if seen && track.middle.is_finite() {
                let cell = lines.tracks.entry(cell_of(track.middle)).or_default();
                cell.push(TrackId::from(number));
            }
        }
        for (number, span) in content.wires.iter().enumerate() {
            let middle = (span.contact[0] + span.contact[1]) * 0.5;
            if middle.is_finite() {
                lines
                    .wires
                    .entry(cell_of(middle))
                    .or_default()
                    .push(number as u32);
            }
        }
        lines
    }
}

/// The tracks of a square.
pub struct TrackPart {
    /// What the models are counted from.
    pub origin: DVec3,
    /// Ballast, roads, water.
    pub bed: PreparedModel,
    /// Rails.
    pub steel: PreparedModel,
    /// The overhead wire, and the rails from afar.
    pub wires: Vec<Wire>,
    /// Where the models of sleepers go: the model, its skin and the places in the world.
    pub sleepers: Vec<(Name, Option<Name>, Vec<DMat4>)>,
}

/// Adds pieces of one material as one mesh, which is one thing to draw.
fn add(model: &mut PreparedModel, pieces: &[Piece], material: MaterialId) {
    let (mut vertices, mut triangles) = (Vec::new(), Vec::new());
    for piece in pieces {
        let first = vertices.len() as u32;
        vertices.extend(piece.vertices.iter().map(|vertex| MeshVertex {
            position: vertex.position,
            normal: vertex.normal,
            uv: vertex.uv,
        }));
        triangles.extend(piece.triangles().iter().map(|corner| first + corner));
    }
    model.add_mesh(&vertices, &triangles, material);
}

/// The materials of the tracks, by the names of the textures.
pub type TrackMaterials = Arc<HashMap<Name, MaterialId>>;

/// Makes the models of the tracks of a square.
pub fn track_part(
    content: &Content,
    lines: &Lines,
    materials: &TrackMaterials,
    grey: MaterialId,
    cell: Cell,
) -> TrackPart {
    let origin = DVec3::new(
        (f64::from(cell.0) + 0.5) * CELL,
        height_near(content, lines, cell),
        (f64::from(cell.1) + 0.5) * CELL,
    );
    let mut part = TrackPart {
        origin,
        bed: PreparedModel::default(),
        steel: PreparedModel::default(),
        wires: Vec::new(),
        sleepers: Vec::new(),
    };
    let tracks = lines.tracks.get(&cell).map(Vec::as_slice).unwrap_or_default();
    if !tracks.is_empty() {
        let info = |name: &str| content.texture_info(name);
        let mesher = Mesher::new(&content.network, &info);
        let usual = RailProfile::default();
        // the pieces of one material make one mesh
        let mut beds: BTreeMap<MaterialId, Vec<Piece>> = BTreeMap::new();
        let mut rails: BTreeMap<MaterialId, Vec<Piece>> = BTreeMap::new();
        for id in tracks {
            let Some(track) = content.network.track(*id) else {
                continue;
            };
            let profile = track
                .rail_profile
                .as_ref()
                .and_then(|name| content.profiles.get(name));
            for piece in mesher.track(*id, profile.unwrap_or(&usual), origin) {
                let material = piece.texture.as_ref().and_then(|name| materials.get(name));
                let to = match piece.part {
                    // the blades move, and are made apart
                    Part::Blade => continue,
                    Part::Rail => &mut rails,
                    Part::Ballast | Part::Surface | Part::Side => &mut beds,
                };
                to.entry(material.copied().unwrap_or(grey))
                    .or_default()
                    .push(piece);
            }
            if let Some(sleepers) = &track.sleepers {
                let places = mesher.sleepers(*id, origin);
                let places = places
                    .iter()
                    .map(|place| DMat4::from_translation(origin) * place.as_dmat4())
                    .collect();
                part.sleepers
                    .push((sleepers.model.clone(), sleepers.skin.clone(), places));
            }
            if track.way == Way::Rail && track.look.as_ref().is_some_and(|look| look.texture.is_some()) {
                rail_lines(content, *id, &mut part.wires);
            }
        }
        for (model, pieces) in [(&mut part.bed, beds), (&mut part.steel, rails)] {
            for (material, pieces) in pieces {
                add(model, &pieces, material);
            }
        }
    }
    for number in lines.wires.get(&cell).map(Vec::as_slice).unwrap_or_default() {
        if let Some(span) = content.wires.get(*number as usize) {
            span_wires(span, &mut part.wires);
        }
    }
    part
}

fn height_near(content: &Content, lines: &Lines, cell: Cell) -> f64 {
    let track = lines
        .tracks
        .get(&cell)
        .and_then(|tracks| content.network.track(*tracks.first()?));
    let span = lines
        .wires
        .get(&cell)
        .and_then(|wires| content.wires.get(*wires.first()? as usize));
    track
        .map(|track| track.middle.y)
        .or(span.map(|span| span.contact[0].y))
        .unwrap_or(0.0)
}

/// Both rails of a track as lines, for the distance.
fn rail_lines(content: &Content, id: TrackId, wires: &mut Vec<Wire>) {
    let Some(track) = content.network.track(id) else {
        return;
    };
    let half = f64::from(track.width.abs()) * 0.5 + 0.035;
    for (number, path) in track.paths.iter().enumerate() {
        let length = path.length();
        if !length.is_finite() || length <= 0.0 {
            continue;
        }
        let steps = (length / LINE_STEP).ceil().clamp(1.0, 400.0);
        let point = |step: f64| content.network.placement(id, number as u8, length * step / steps);
        let mut last = point(0.0);
        for step in 1..=steps as u32 {
            let next = point(f64::from(step));
            for side in [half, -half] {
                wires.push(Wire {
                    from: last.position + last.across() * side,
                    to: next.position + next.across() * side,
                    thickness: 0.07,
                    colour: Vec3::new(0.085, 0.075, 0.065),
                    nearest: LINES_FROM,
                });
            }
            last = next;
        }
    }
}

/// The colour of a wire by its metal and its age, as authored; `wire_color` of the original.
pub fn wire_colour(material: WireMaterial, damage: i32) -> Vec3 {
    let old = damage & 1 != 0;
    let mut colour = match (material, old) {
        (WireMaterial::None, _) => Vec3::ZERO,
        (WireMaterial::Copper, true) => Vec3::new(0.0, 0.325_49, 0.288_235),
        (WireMaterial::Copper, false) => Vec3::new(0.350_98, 0.225_49, 0.1),
        (WireMaterial::Aluminium, true) => Vec3::splat(0.1),
        (WireMaterial::Aluminium, false) => Vec3::splat(0.25),
    };
    if !old && damage & 4 != 0 {
        colour = Vec3::new(0.06, 0.055, 0.05);
    } else if !old && damage & 2 != 0 {
        colour *= 0.75;
    }
    colour
}

fn span_wires(span: &Traction, wires: &mut Vec<Wire>) {
    let origin = span.contact[0];
    if !origin.is_finite() {
        return;
    }
    let colour = wire_colour(span.material, span.damage).powf(2.2);
    // the number says how far off the original still draws the line, mostly 2; a contact wire has 12 mm
    let thickness = if span.wire_thickness.is_finite() {
        0.006 * span.wire_thickness.clamp(1.0, 3.0)
    } else {
        0.012
    };
    for [from, to] in wire_lines(span, origin) {
        wires.push(Wire {
            from: origin + from.as_dvec3(),
            to: origin + to.as_dvec3(),
            thickness,
            colour,
            nearest: 0.0,
        });
    }
}

/// The blades of a switch as they lie now, around its middle.
pub fn blades(
    content: &Content,
    network: &Network,
    materials: &TrackMaterials,
    grey: MaterialId,
    id: TrackId,
) -> Option<(PreparedModel, DVec3)> {
    let track = network
        .track(id)
        .filter(|track| track.kind == TrackKind::Switch)?;
    let info = |name: &str| content.texture_info(name);
    let mesher = Mesher::new(network, &info);
    let profile = track
        .rail_profile
        .as_ref()
        .and_then(|name| content.profiles.get(name));
    let mut model = PreparedModel::default();
    let pieces = match profile {
        Some(profile) => mesher.blades(id, profile, track.middle),
        None => mesher.blades(id, &RailProfile::default(), track.middle),
    };
    for piece in &pieces {
        let material = piece.texture.as_ref().and_then(|name| materials.get(name));
        add(
            &mut model,
            std::slice::from_ref(piece),
            material.copied().unwrap_or(grey),
        );
    }
    (!pieces.is_empty()).then_some((model, track.middle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_to_a_square() {
        assert_eq!(cell_distance((0, 0), DVec3::new(10.0, 5.0, 399.0)), 0.0);
        assert_eq!(cell_distance((1, 0), DVec3::new(100.0, 5.0, 10.0)), 300.0);
        assert_eq!(cell_distance((-1, -1), DVec3::new(3.0, 5.0, 4.0)), 5.0);
        assert_eq!(cell_of(DVec3::new(-0.5, 0.0, 400.0)), (-1, 1));
    }

    #[test]
    fn wires_by_metal_and_age() {
        let copper = |damage| wire_colour(WireMaterial::Copper, damage);
        assert!(copper(0).x > copper(0).y, "new copper is red");
        assert!(copper(1).y > copper(1).x, "old copper is green");
        assert!((copper(2).x - copper(0).x * 0.75).abs() < 1e-6);
        assert!(copper(4).max_element() < 0.07);
    }
}
