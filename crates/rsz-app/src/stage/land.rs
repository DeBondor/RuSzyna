// SPDX-License-Identifier: MPL-2.0
//! The ground, the tracks and the wires as models for the card, made on other threads square by square.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rsz_core::TrackId;
use rsz_core::glam::{DMat4, DVec3, Vec3};
use rsz_render::frame::{Instance, Wire};
use rsz_render::mesh::MeshVertex;
use rsz_render::nature::clump_of;
use rsz_render::{MaterialId, ModelId, PreparedModel};
use rsz_scenery::{Name, TrackKind, Way};
use rsz_sim::objects::Shown;
use rsz_track::Blades;
use rsz_track::catenary::powerline::span_reach;
use rsz_track::look::{ChunkId, Look};
use rsz_track::mesh::{Mesher, Part, Piece, RailProfile};

use crate::content::Content;
use crate::content::ground::Square;
use crate::stage::line::rails::{Materials, is_drawn, plain};
use crate::stage::line::swept::USUAL;
use crate::stage::line::wires::{Strand, StrandId, distance_to as span_distance};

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

/// A square of the ground of a kilometre.
pub type Plot = Square;

/// Makes the models of a square of the ground: one for each range it is seen in. `clumps`: the materials of the upright planes of clumps of
/// grass painted with each surface, none if no blades stand in their place.
pub fn ground_parts(
    content: &Content,
    materials: &[MaterialId],
    clumps: &[Option<MaterialId>],
    plot: Plot,
) -> Vec<GroundPart> {
    let mut parts: BTreeMap<(u32, u32), GroundPart> = BTreeMap::new();
    for mesh in content.ground.read(plot) {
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
        match clumps.get(mesh.surface as usize).copied().flatten() {
            Some(planes) => {
                let corner = |index: u32| mesh.vertices[index as usize].position.as_dvec3();
                let is_plane = |corners: &&[u32; 3]| clump_of(corners.map(corner)).is_some();
                let (upright, level): (Vec<&[u32; 3]>, Vec<_>) =
                    mesh.indices.as_chunks::<3>().0.iter().partition(is_plane);
                for (triangles, material) in [(level, *material), (upright, planes)] {
                    if !triangles.is_empty() {
                        let indices: Vec<u32> = triangles.into_iter().flatten().copied().collect();
                        part.model.add_mesh(&mesh.vertices, &indices, material);
                    }
                }
            }
            None => {
                part.model.add_mesh(&mesh.vertices, &mesh.indices, *material);
            }
        }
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
    /// The wires.
    pub wires: HashMap<Cell, Vec<StrandId>>,
    /// Those of power lines over 100 m long with their supports, and how much farther away than others they are still seen from the
    /// square of their middle ([`span_reach`]).
    long: Vec<(StrandId, [DVec3; 2])>,
    farther: HashMap<Cell, f64>,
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
        let mut hang = |id: StrandId, ends: [DVec3; 2]| {
            let middle = (ends[0] + ends[1]) * 0.5;
            if middle.is_finite() {
                lines.wires.entry(cell_of(middle)).or_default().push(id);
            }
        };
        for (number, span) in content.wires.iter().enumerate() {
            hang(StrandId::Span(number as u32), span.contact);
        }
        if let Some(line) = &content.structures.line {
            for (number, span) in line.catenary.spans.iter().enumerate() {
                hang(StrandId::Typed(number as u32), span.traction.contact);
            }
        }
        let mut spans = Vec::new();
        for (line, span) in content.structures.power_spans() {
            let points = content
                .structures
                .power
                .lines
                .get(line)
                .map(|line| &line.what.points);
            let end = |point: usize| points.and_then(|points| Some(points.get(point)?.at));
            if let (Some(from), Some(to)) = (end(span), end(span + 1)) {
                hang(StrandId::Power(line as u32, span as u32), [from, to]);
                spans.push((StrandId::Power(line as u32, span as u32), [from, to]));
            }
        }
        for (id, ends) in spans {
            lines.keep_long(id, ends);
        }
        lines
    }

    fn keep_long(&mut self, id: StrandId, ends: [DVec3; 2]) {
        let (middle, reach) = (ends[0].midpoint(ends[1]), span_reach(ends[0].distance(ends[1])));
        if reach > 0.0 && middle.is_finite() {
            self.long.push((id, ends));
            let farther = self.farther.entry(cell_of(middle)).or_default();
            *farther = farther.max(reach);
        }
    }

    /// How much farther away than others the lines of a square are seen: it has the middle of a long span, whose ends are near first.
    pub fn farther(&self, cell: Cell) -> f64 {
        self.farther.get(&cell).copied().unwrap_or_default()
    }

    /// The wires of the squares some metres around a place, and those long spans which come as near.
    pub fn wires_near(&self, place: DVec3, reach: f64) -> Vec<StrandId> {
        let mut found = self.wires_around(place, reach);
        let near = self
            .long
            .iter()
            .filter(|(_, ends)| span_distance(*ends, place) <= reach);
        for (id, _) in near {
            if !found.contains(id) {
                found.push(*id);
            }
        }
        found
    }

    /// Spans are mostly at most some hundred metres long.
    fn wires_around(&self, place: DVec3, reach: f64) -> Vec<StrandId> {
        let reach = DVec3::splat(reach + 60.0);
        let (low, high) = (cell_of(place - reach), cell_of(place + reach));
        (low.0..=high.0)
            .flat_map(|x| (low.1..=high.1).map(move |z| (x, z)))
            .filter_map(|cell| self.wires.get(&cell))
            .flatten()
            .copied()
            .collect()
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
    /// The ballast of the tracks which are drawn in 3D from near.
    pub ballast: PreparedModel,
    /// The overhead wire, and the rails from afar.
    pub wires: Vec<Wire>,
    /// Where the models of sleepers go: the model, its skin and the places in the world.
    pub sleepers: Vec<(Name, Option<Name>, Vec<DMat4>)>,
    /// What is hidden in it.
    pub shown: Arc<Shown>,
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

/// How the tracks look in 3D, their materials, and the chunks of the square.
pub type Rails<'r> = (&'r Look, &'r Materials, &'r [ChunkId]);

/// The materials of the tracks, by the names of the textures.
pub type TrackMaterials = Arc<HashMap<Name, MaterialId>>;

/// Whether no event has hidden a track. One the scenery itself hides has no textures, so that showing it shows nothing, as in MaSzyna.
pub fn is_shown(shown: &Shown, track: TrackId) -> bool {
    shown.tracks.get(&track).copied().unwrap_or(true)
}

/// Makes the models of the tracks of a square.
pub fn track_part(
    content: &Content,
    lines: &Lines,
    materials: &TrackMaterials,
    grey: MaterialId,
    cell: Cell,
    in_3d: Option<Rails<'_>>,
    shown: &Arc<Shown>,
) -> TrackPart {
    let height = height_near(content, lines, cell).or_else(|| {
        let (look, _, chunks) = in_3d?;
        Some(look.chunks().get(chunks.first()?.0 as usize)?.centre.y)
    });
    let origin = DVec3::new(
        (f64::from(cell.0) + 0.5) * CELL,
        height.unwrap_or(0.0),
        (f64::from(cell.1) + 0.5) * CELL,
    );
    let mut part = TrackPart {
        origin,
        bed: PreparedModel::default(),
        steel: PreparedModel::default(),
        ballast: PreparedModel::default(),
        wires: Vec::new(),
        sleepers: Vec::new(),
        shown: Arc::clone(shown),
    };
    let tracks = lines.tracks.get(&cell).map(Vec::as_slice).unwrap_or_default();
    if !tracks.is_empty() {
        let info = |name: &str| content.texture_info(name);
        let mesher = Mesher::new(&content.network, &info);
        let usual = usual_profile(content);
        // the pieces of one material make one mesh
        let mut beds: BTreeMap<MaterialId, Vec<Piece>> = BTreeMap::new();
        let mut rails: BTreeMap<MaterialId, Vec<Piece>> = BTreeMap::new();
        for id in tracks {
            let Some(track) = content.network.track(*id).filter(|_| is_shown(shown, *id)) else {
                continue;
            };
            let profile = track
                .rail_profile
                .as_ref()
                .and_then(|name| content.profiles.get(name));
            // turntables turn, so each is a model of its own
            let apart = track.kind == TrackKind::Table || in_3d.is_some() && is_drawn(track);
            let pieces = if apart {
                Vec::new()
            } else {
                mesher.track(*id, profile.unwrap_or(usual), origin)
            };
            for piece in pieces {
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
            if let Some(sleepers) = track.sleepers.as_ref().filter(|_| !apart) {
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
    if let Some((look, materials, chunks)) = in_3d {
        [part.steel, part.ballast] = plain(look, chunks, materials, origin);
    }
    for id in lines.wires.get(&cell).map(Vec::as_slice).unwrap_or_default() {
        if id.is_seen(content, shown) {
            Strand::of(content, *id).lines(&mut part.wires);
        }
    }
    part
}

fn height_near(content: &Content, lines: &Lines, cell: Cell) -> Option<f64> {
    let track = lines
        .tracks
        .get(&cell)
        .and_then(|tracks| content.network.track(*tracks.first()?));
    let span = lines
        .wires
        .get(&cell)
        .and_then(|wires| Some(Strand::of(content, *wires.first()?).run[0]));
    track.map(|track| track.middle.y).or(span.map(|place| place.y))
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
                    ..Wire::default()
                });
            }
            last = next;
        }
    }
}

/// The profile of the rails of a track which names none.
fn usual_profile(content: &Content) -> &RailProfile {
    static OURS: std::sync::LazyLock<RailProfile> = std::sync::LazyLock::new(RailProfile::default);
    content.profiles.get(USUAL).unwrap_or(&OURS)
}

/// The blades of a switch as they lie now, around its middle.
pub fn blades(
    content: &Content,
    state: &Blades,
    materials: &TrackMaterials,
    grey: MaterialId,
    id: TrackId,
) -> Option<PreparedModel> {
    let network = &content.network;
    let track = network
        .track(id)
        .filter(|track| track.kind == TrackKind::Switch)?;
    let info = |name: &str| content.texture_info(name);
    let mesher = Mesher::new(network, &info);
    let profile = track
        .rail_profile
        .as_ref()
        .and_then(|name| content.profiles.get(name))
        .unwrap_or(usual_profile(content));
    let mut model = PreparedModel::default();
    let pieces = mesher.blades_at(id, state, profile, track.middle);
    for piece in &pieces {
        let material = piece.texture.as_ref().and_then(|name| materials.get(name));
        add(
            &mut model,
            std::slice::from_ref(piece),
            material.copied().unwrap_or(grey),
        );
    }
    (!pieces.is_empty()).then_some(model)
}

/// A turntable's track as the scenery lays it, against its middle.
pub fn table(
    content: &Content,
    materials: &TrackMaterials,
    grey: MaterialId,
    id: TrackId,
) -> Option<PreparedModel> {
    let track = content.network.track(id)?;
    let info = |name: &str| content.texture_info(name);
    let mesher = Mesher::new(&content.network, &info);
    let own = track
        .rail_profile
        .as_ref()
        .and_then(|name| content.profiles.get(name));
    let usual = usual_profile(content);
    let mut model = PreparedModel::default();
    for piece in &mesher.track(id, own.unwrap_or(usual), track.middle) {
        let material = piece.texture.as_ref().and_then(|name| materials.get(name));
        add(
            &mut model,
            std::slice::from_ref(piece),
            material.copied().unwrap_or(grey),
        );
    }
    Some(model)
}

/// Where a turntable's track stands which is turned: from the place [`table`] makes it in to that of now.
pub fn turned(track: &rsz_track::Track, turn: Option<rsz_track::Turn>) -> DMat4 {
    let Some(turn) = turn else {
        return DMat4::from_translation(track.middle);
    };
    let path = track.path(0);
    let along = path.end(1) - path.end(0);
    let angle = f64::from(turn.angle).to_radians() - along.x.atan2(along.z);
    DMat4::from_translation(track.middle + turn.shift) * DMat4::from_rotation_y(angle)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A span of a high voltage line is counted from its middle, but its wires are near at its poles first (`SpanReach`, entry 206).
    #[test]
    fn a_long_span_is_found_at_its_pole_and_seen_from_farther() {
        let mut lines = Lines::default();
        let (long, short) = (StrandId::Power(0, 0), StrandId::Power(0, 1));
        let pole = DVec3::new(390.0, 0.0, 200.0);
        for (id, end) in [(long, 1290.0), (short, 470.0)] {
            let ends = [pole, pole.with_x(end)];
            let middle = cell_of(ends[0].midpoint(ends[1]));
            lines.wires.entry(middle).or_default().push(id);
            lines.keep_long(id, ends);
        }
        // 900 m: its middle is two squares away
        let mut found = lines.wires_near(pole - DVec3::X * 80.0, 130.0);
        found.sort_by_key(|id| *id == short);
        assert_eq!(found, [long, short]);
        assert!(!lines.wires_near(pole - DVec3::X * 200.0, 130.0).contains(&long));
        assert_eq!((lines.farther((2, 0)), lines.farther((1, 0))), (400.0, 0.0));
    }

    #[test]
    fn distances_to_a_square() {
        assert_eq!(cell_distance((0, 0), DVec3::new(10.0, 5.0, 399.0)), 0.0);
        assert_eq!(cell_distance((1, 0), DVec3::new(100.0, 5.0, 10.0)), 300.0);
        assert_eq!(cell_distance((-1, -1), DVec3::new(3.0, 5.0, 4.0)), 5.0);
        assert_eq!(cell_of(DVec3::new(-0.5, 0.0, 400.0)), (-1, 1));
    }
}
