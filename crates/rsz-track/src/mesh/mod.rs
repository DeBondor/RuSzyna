// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp
//! What is drawn of the tracks, as plain vertices: rails, blades, ballast, roads, shoulders, banks, wires, and where the models
//! of the sleepers go.
//!
//! ```
//! # use rsz_track::{Network, NoNames, Settings, mesh::{Mesher, RailProfile, TextureInfo}};
//! # use rsz_core::glam::DVec3;
//! # let network = Network::new([], &NoNames, Settings::default(), &rsz_text::Diagnostics::default());
//! let mesher = Mesher::new(&network, &|_texture| TextureInfo::default());
//! let profile = RailProfile::default();
//! for (index, track) in network.tracks().iter().enumerate() {
//!     for piece in mesher.track(index.into(), &profile, track.middle) {
//!         let indices = piece.triangles();
//!     }
//! }
//! ```

mod crossing;
mod loft;
mod profile;
mod sleepers;
mod wires;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use rsz_core::TrackId;
use rsz_core::glam::{DVec3, Vec2, Vec3};
use rsz_scenery::{Name, TrackKind, Way};

pub use profile::{MOST_POINTS, RailProfile};
pub use wires::wire_lines;

use crate::network::Network;
use crate::state::{Blades, THROW};
use crate::track::Track;
use loft::{Loft, Span};
use profile::Shoulders;

/// The length of a texture where nothing says it, metres.
const TEXTURE_LENGTH: f32 = 4.0;
/// How far a texture of the ballast is looked for from track to track.
const FARTHEST: usize = 64;
/// How far the ballast of one path of a switch is put under that of the other one, metres.
const UNDER: f32 = 0.025;

/// A corner of a triangle, or a point of a profile.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    /// Against the origin asked for, metres.
    pub position: Vec3,
    /// The unit normal.
    pub normal: Vec3,
    /// The place on the texture.
    pub uv: Vec2,
}

impl Vertex {
    fn new(x: f32, y: f32, normal: Vec3, u: f32) -> Self {
        Self {
            position: Vec3::new(x, y, 0.0),
            normal,
            uv: Vec2::new(u, 0.0),
        }
    }
}

/// What a piece is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// A rail.
    Rail,
    /// A blade of a switch: drawn anew while it moves, see [`Mesher::blades`].
    Blade,
    /// The ballast.
    Ballast,
    /// The surface of a road or of a river.
    Surface,
    /// A shoulder or a pavement of a road, or a bank of a river.
    Side,
}

/// A piece of what is drawn, with one texture.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// What it is of.
    pub part: Part,
    /// The texture, as the scenery names it.
    pub texture: Option<Name>,
    /// Triangle strips, one after another, each of [`strip`](Self::strip) vertices; or one fan.
    pub vertices: Vec<Vertex>,
    /// The number of vertices in a strip. 0: the piece is a fan about its first vertex.
    pub strip: usize,
}

impl Piece {
    /// The triangles, as numbers of the vertices, each going round the same way.
    pub fn triangles(&self) -> Vec<u32> {
        let mut indices = Vec::new();
        if self.strip == 0 {
            for index in 2..self.vertices.len() as u32 {
                indices.extend([0, index - 1, index]);
            }
            return indices;
        }
        for strip in 0..self.vertices.len() / self.strip {
            let first = (strip * self.strip) as u32;
            for index in 0..(self.strip as u32).saturating_sub(2) {
                let corner = first + index;
                let odd = index & 1;
                indices.extend([corner + odd, corner + 1 - odd, corner + 2]);
            }
        }
        indices
    }
}

/// What the material of a texture says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextureInfo {
    /// Sleepers of this kind are painted on it, as far as somebody looked.
    pub sleepers: Option<crate::look::SleeperKind>,
    /// Metres it covers along the track. None: as the scenery says for the track.
    pub length: Option<f32>,
    /// Its width by its height. Only for roads.
    pub ratio: f32,
}

impl Default for TextureInfo {
    fn default() -> Self {
        Self {
            length: None,
            ratio: 1.0,
            sleepers: None,
        }
    }
}

/// Makes what is drawn of the tracks of a network, as they are now.
pub struct Mesher<'a> {
    network: &'a Network,
    textures: &'a dyn Fn(&str) -> TextureInfo,
    /// The texture of the ballast of each track.
    ballast: Arc<[Option<Name>]>,
}

/// The lengths of the textures of a track.
struct Tiles {
    length: f32,
    ratio: f32,
}

/// Finds the texture of the ballast of each track.
struct Ballast<'a> {
    network: &'a Network,
    own: Vec<Option<Name>>,
}

impl Ballast<'_> {
    fn copy(&mut self, index: usize, from: Option<usize>, depth: usize) -> Option<Name> {
        let track = &self.network.tracks[index];
        if track.way != Way::Rail {
            return None;
        }
        // the original doesn't stop in a ring of tracks with no ballast
        if self.own[index].is_some() || depth > FARTHEST {
            return self.own[index].clone();
        }
        let [start, end] = self.network.live[index].links[0].map(|link| link.map(|link| link.track.index()));
        let is_switch = |other: Option<usize>| {
            other.is_some_and(|other| self.network.tracks[other].kind == TrackKind::Switch)
        };
        let looks = match track.kind {
            TrackKind::Plain => is_switch(start) || is_switch(end),
            TrackKind::Switch => true,
            _ => false,
        };
        if looks {
            for other in [start, end]
                .into_iter()
                .flatten()
                .filter(|other| Some(*other) != from)
            {
                self.own[index] = self.copy(other, Some(index), depth + 1);
                if self.own[index].is_some() {
                    break;
                }
            }
        }
        self.own[index].clone()
    }
}

impl<'a> Mesher<'a> {
    /// Gets ready, with what the materials say of the textures.
    pub fn new(network: &'a Network, textures: &'a dyn Fn(&str) -> TextureInfo) -> Self {
        let own = |track: &Track| match track.kind {
            TrackKind::Switch => track.switch.trackbed.clone(),
            _ => track.look.as_ref().and_then(|look| look.side_texture.clone()),
        };
        let mut found = Ballast {
            network,
            own: network.tracks().iter().map(own).collect(),
        };
        // a switch, and a track beside one, has the ballast of its neighbours if it has none of its own
        for index in 0..network.tracks().len() {
            found.copy(index, None, 0);
        }
        let ballast = found.own.into();
        Self {
            network,
            textures,
            ballast,
        }
    }

    /// The same with the textures of the ballast another one found, of the same tracks joined the same way: nothing is looked at but
    /// the tracks which are drawn.
    pub fn with_ballast(
        network: &'a Network,
        textures: &'a dyn Fn(&str) -> TextureInfo,
        ballast: Arc<[Option<Name>]>,
    ) -> Self {
        Self {
            network,
            textures,
            ballast,
        }
    }

    /// The textures of the ballast of all tracks, for [`Mesher::with_ballast`].
    pub fn into_ballast(self) -> Arc<[Option<Name>]> {
        self.ballast
    }

    /// The texture of the ballast of a track: its own, or that of a neighbour.
    pub fn ballast(&self, track: TrackId) -> Option<&Name> {
        self.ballast.get(track.index())?.as_ref()
    }

    fn tiles(&self, track: &Track, texture: Option<&Name>) -> Tiles {
        let own = track
            .look
            .as_ref()
            .map_or(TEXTURE_LENGTH, |look| look.texture_length);
        let info = texture.map(|name| (self.textures)(name)).unwrap_or_default();
        Tiles {
            length: info.length.filter(|length| *length >= 0.0).unwrap_or(own),
            // the original looks at the pictures of roads only
            ratio: if track.way == Way::Road { info.ratio } else { 1.0 },
        }
    }

    /// The next track, if this one is drawn with its profile at the end.
    fn widened(&self, index: usize) -> Option<&Track> {
        let track = &self.network.tracks[index];
        let next = self.network.live[index].links[0][1].filter(|_| track.widens)?;
        Some(&self.network.tracks[next.track.index()])
    }

    fn loft(&self, index: usize, path: usize, rail: f32, origin: DVec3) -> Loft<'_> {
        Loft::new(self.network, index, path, rail, origin)
    }

    /// What is drawn of a track, with its vertices against an origin. Nothing for one which can't be seen. The rails have
    /// the profile the scenery names in [`Track::rail_profile`].
    pub fn track(&self, track: TrackId, profile: &RailProfile, origin: DVec3) -> Vec<Piece> {
        let index = track.index();
        let Some(owner) = self.network.track(track).filter(|owner| owner.look.is_some()) else {
            return Vec::new();
        };
        match (owner.way, owner.kind) {
            (Way::Rail, TrackKind::Plain | TrackKind::Table) => self.plain(index, profile, origin),
            (Way::Rail, TrackKind::Switch) => {
                let mut pieces = self.blades(track, profile, origin);
                pieces.extend(self.switch_rails(index, profile, origin));
                pieces.extend(self.switch_ballast(index, profile, origin));
                pieces
            }
            (Way::Road | Way::Water, TrackKind::Plain) => self.road(index, origin),
            (Way::Road, TrackKind::Cross) => self.crossing(index, origin),
            _ => Vec::new(),
        }
    }

    fn plain(&self, index: usize, profile: &RailProfile, origin: DVec3) -> Vec<Piece> {
        let track = &self.network.tracks[index];
        let loft = self.loft(index, 0, profile.height(), origin);
        let mut pieces = Vec::new();
        if let Some(texture) = &self.ballast[index] {
            let mut bed = self.bed_profile(index, 0, profile);
            if let Some(sleepers) = &track.sleepers {
                // moved so that the model of a sleeper lies level with it
                for point in &mut bed {
                    point.position.y += sleepers.trackbed_height;
                }
            }
            let span = Span::new(canted(track), self.tiles(track, Some(texture)).length);
            pieces.push(loft.piece(Part::Ballast, Some(texture), &bed, &span));
        }
        if let Some(texture) = track.look.as_ref().and_then(|look| look.texture.as_ref()) {
            let next = self.widened(index).map(|next| next.width);
            let span = Span::new(canted(track), self.tiles(track, Some(texture)).length);
            for rail in profile.rails(track, next) {
                pieces.push(loft.piece(Part::Rail, Some(texture), &rail, &span));
            }
        }
        pieces
    }

    /// The textures of the rails of both paths of a switch.
    fn rail_textures(track: &Track) -> impl Iterator<Item = (usize, &Name)> {
        let look = track.look.as_ref();
        let both = look.map(|look| [look.texture.as_ref(), look.side_texture.as_ref()]);
        (both.into_iter().flatten().enumerate()).filter_map(|(path, texture)| Some((path, texture?)))
    }

    /// The blades of a switch as they lie now, up to where the fixed rails begin.
    pub fn blades(&self, track: TrackId, profile: &RailProfile, origin: DVec3) -> Vec<Piece> {
        self.blades_at(track, &self.network.blades(track), profile, origin)
    }

    /// The same for blades which lie otherwise than in the network the mesher was made for.
    pub fn blades_at(
        &self,
        track: TrackId,
        blades: &Blades,
        profile: &RailProfile,
        origin: DVec3,
    ) -> Vec<Piece> {
        let index = track.index();
        let mut pieces = Vec::new();
        let Some(owner) = self
            .network
            .track(track)
            .filter(|owner| owner.kind == TrackKind::Switch)
        else {
            return pieces;
        };
        let rails = profile.rails(owner, None);
        let [outer, inner] = blades.offsets();
        let blades = profile.blades(owner);
        for (path, texture) in Self::rail_textures(owner) {
            let loft = self.loft(index, path, profile.height(), origin);
            let length = self.tiles(owner, Some(texture)).length;
            let right = blade_is_right(owner, path);
            let opening = if path == 0 { inner } else { THROW - outer };
            let offset = if right { opening } else { -opening };
            let end = blade_intervals(owner, path);
            // the blade as it gets thicker, and the part of it which is a rail already
            let thin = Span {
                transition: true,
                end: end / 2,
                aside: [offset, offset / 2.0],
                ..Span::new(true, length)
            };
            let thick = Span {
                skip: end / 2,
                end,
                aside: [offset / 2.0, 0.0],
                ..Span::new(false, length)
            };
            let side = usize::from(!right);
            pieces.push(loft.piece(Part::Blade, Some(texture), &blades[side], &thin));
            pieces.push(loft.piece(Part::Blade, Some(texture), &rails[side], &thick));
        }
        pieces
    }

    /// The rails of a switch which don't move.
    fn switch_rails(&self, index: usize, profile: &RailProfile, origin: DVec3) -> Vec<Piece> {
        let track = &self.network.tracks[index];
        let rails = profile.rails(track, None);
        let mut pieces = Vec::new();
        for (path, texture) in Self::rail_textures(track) {
            let loft = self.loft(index, path, profile.height(), origin);
            let whole = Span::new(false, self.tiles(track, Some(texture)).length);
            let behind = Span {
                skip: blade_intervals(track, path),
                ..whole
            };
            let side = usize::from(!blade_is_right(track, path));
            pieces.push(loft.piece(Part::Rail, Some(texture), &rails[side], &behind));
            pieces.push(loft.piece(Part::Rail, Some(texture), &rails[1 - side], &whole));
        }
        pieces
    }

    /// The ballast of both paths of a switch, one laid a little under the other where they cover each other.
    fn switch_ballast(&self, index: usize, profile: &RailProfile, origin: DVec3) -> Option<Piece> {
        let track = &self.network.tracks[index];
        let texture = self.ballast[index].as_ref()?;
        let span = Span::new(true, self.tiles(track, Some(texture)).length);
        let lofts = [0, 1].map(|path| self.loft(index, path, profile.height(), origin));
        let beds = [0, 1].map(|path| self.bed_profile(index, path, profile));
        let mut laid = [0, 1].map(|path| lofts[path].run(&beds[path], &span, None));
        if laid[0].len() != laid[1].len() {
            // a path of several curves has more intervals than the other: both in as many equal ones
            let steps = track.path(0).intervals().max(track.path(1).intervals());
            laid = [0, 1].map(|path| lofts[path].steps(&beds[path], span.length, steps));
        }
        let strip = beds[0].len();
        let mut vertices = Vec::with_capacity(laid[0].len() + laid[1].len());
        // the edge of each which the other one covers
        let lowered = if track.turns_right { [2, 6] } else { [6, 2] };
        let [main, side] = &mut laid;
        for (main, side) in main.chunks_exact_mut(strip).zip(side.chunks_exact_mut(strip)) {
            for (vertices, first) in [&mut *main, &mut *side].into_iter().zip(lowered) {
                for vertex in vertices.iter_mut().skip(first).take(2) {
                    vertex.position.y -= UNDER;
                }
            }
            vertices.extend_from_slice(main);
            vertices.extend_from_slice(side);
        }
        Some(Piece {
            part: Part::Ballast,
            texture: Some(texture.clone()),
            vertices,
            strip,
        })
    }

    fn bed_profile(&self, index: usize, path: usize, profile: &RailProfile) -> Vec<Vertex> {
        let track = &self.network.tracks[index];
        let tiles = self.tiles(track, self.ballast[index].as_ref());
        // a neighbour of a kind other than a switch
        let neighbour = |end: usize| {
            let link = self.network.live[index].links[path][end]?;
            Some(&self.network.tracks[link.track.index()]).filter(|other| other.kind != TrackKind::Switch)
        };
        profile::bed(track, neighbour(0), neighbour(1), profile.height(), tiles.length)
    }

    fn road(&self, index: usize, origin: DVec3) -> Vec<Piece> {
        let track = &self.network.tracks[index];
        let Some(look) = &track.look else {
            return Vec::new();
        };
        let water = track.way == Way::Water;
        let next = self.widened(index);
        // the length of the texture of water is that of the scenery
        let length = |tiles: &Tiles| if water { look.texture_length } else { tiles.length };
        let loft = self.loft(index, 0, 0.0, origin);
        let tiles = self.tiles(track, look.texture.as_ref());
        let transition = canted(track);
        let road = profile::road(track, next, tiles.ratio * tiles.length, transition);
        let mut pieces = Vec::new();
        if let Some(texture) = &look.texture {
            let span = Span::new(transition, length(&tiles));
            pieces.push(loft.piece(Part::Surface, Some(texture), &road, &span));
        }
        if let Some(texture) = &look.side_texture {
            let tiles = self.tiles(track, Some(texture));
            let sides = Shoulders::new(track, next, &road, tiles.ratio * tiles.length);
            let span = Span::new(transition, length(&tiles));
            let high = water || track.bed_height() >= 0.0;
            for (side, wide) in sides.both.iter().zip([look.slope, look.width]) {
                if high || wide != 0.0 {
                    pieces.push(loft.piece(Part::Side, Some(texture), side, &span));
                }
            }
        }
        pieces
    }
}

/// Whether the profile of a track differs at its ends, by its cant or by its width.
fn canted(track: &Track) -> bool {
    let path = track.path(0);
    let mut rolls = path
        .rolls()
        .into_iter()
        .chain([path.design_roll(0), path.design_roll(1)]);
    track.widens || rolls.any(|roll| roll != 0.0)
}

/// Whether the blade of a path of a switch is its right rail. It is the left one on the other path.
fn blade_is_right(track: &Track, path: usize) -> bool {
    track.turns_right == (path == 0)
}

/// How many intervals from the start of a path of a switch its blade takes.
fn blade_intervals(track: &Track, path: usize) -> usize {
    (track.path(path as u8).intervals() as f64 * 0.65).ceil() as usize
}
