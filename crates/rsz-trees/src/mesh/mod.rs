// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treemesh.h, world/trees/treemesh.cpp
//! Tree geometry generation from a skeleton: bark tubes, leaves, needle tufts/sprays, clumps, twigs, flowers, and fruits.

use rsz_core::glam::{Vec2, Vec3, Vec4};

use crate::math::{TreeRng, hash_text};
use crate::skeleton::{Instance, Skeleton};
use crate::species::Species;

mod bark;
mod blossom;
mod detail;
mod leaves;
mod shapes;

use detail::{Detail, detail_of};

/// Number of levels of detail generated for each tree (`0` nearest to `3` farthest).
pub const LEVELS: usize = 4;

/// Added to the flutter phase of leaves in detailed mode so shaders identify leaves for per-tree tinting without
/// changing their flutter cycle.
pub const LEAF_MARK: f32 = 2.0;

const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

/// Kind of geometry contained in a [`MeshPart`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PartKind {
    /// Trunk and branch bark tubes.
    Bark = 0,
    /// Leaves or needle sprays/tufts.
    Leaves = 1,
    /// Spring blossoms.
    Flowers = 2,
    /// Hanging fruits or acorns.
    Fruits = 3,
    /// Distant bare-crown twig haze clumps.
    Twigs = 4,
    /// Multi-segment species-outlined leaves for close viewing (`treegenx.detail`).
    ShapedLeaves = 5,
}

/// One vertex of a generated tree mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Position in metres from the foot of the tree (`y` up).
    pub position: Vec3,
    /// Lighting normal.
    pub normal: Vec3,
    /// Texture coordinates.
    pub uv: Vec2,
    /// Tangent vector and handedness sign in `w`.
    pub tangent: Vec4,
    /// Driving wind bone index.
    pub bone: u8,
    /// Flutter cycle phase (`0..=1`, plus [`LEAF_MARK`] on detailed leaves).
    pub phase: f32,
    /// Flutter amplitude weight (`0..=1`).
    pub flex: f32,
    /// Seasonal leaf order (`0..=1`).
    pub rank: f32,
    /// Canopy ambient shade (`0` deep inside crown to `1` on outside).
    pub shade: f32,
    /// Independent branch swing amplitude at 10 m/s wind, metres (`0` on trunk).
    pub swing: f32,
}

impl Default for Vertex {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            normal: Vec3::Y,
            uv: Vec2::ZERO,
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
            bone: 0,
            phase: 0.0,
            flex: 0.0,
            rank: 0.0,
            shade: 1.0,
            swing: 0.0,
        }
    }
}

/// One material/semantic sub-part of a [`TreeMesh`].
#[derive(Clone, Debug, PartialEq)]
pub struct MeshPart {
    /// Part kind.
    pub kind: PartKind,
    /// Whether triangles are visible from both sides.
    pub two_sided: bool,
    /// Whether normals point out of the crown uniformly on both sides (drawn without backface culling).
    pub lit_as_crown: bool,
    /// Part vertices.
    pub vertices: Vec<Vertex>,
    /// Triangle indices (multiples of 3).
    pub indices: Vec<u32>,
}

/// Geometry of a tree at a single level of detail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeMesh {
    /// Non-empty geometry parts.
    pub parts: Vec<MeshPart>,
    /// Level of detail index (`0..LEVELS`).
    pub level: i32,
}

impl TreeMesh {
    /// Total number of triangles across all parts.
    #[must_use]
    pub fn triangles(&self) -> usize {
        self.parts.iter().map(|part| part.indices.len() / 3).sum()
    }

    /// Finds a part by kind, if present.
    #[must_use]
    pub fn find(&self, kind: PartKind) -> Option<&MeshPart> {
        self.parts.iter().find(|part| part.kind == kind)
    }
}

fn swinging_bone(grown: &Skeleton, mut index: usize) -> usize {
    loop {
        let parent = grown.bones[index].parent;
        if parent < 0 || !grown.bones[parent as usize].branch {
            return index;
        }
        index = parent as usize;
    }
}

fn swing_branches(mesh: &mut TreeMesh, grown: &Skeleton) {
    for part in &mut mesh.parts {
        for point in &mut part.vertices {
            let bone_idx = usize::from(point.bone);
            if bone_idx >= grown.bones.len() || !grown.bones[bone_idx].branch {
                continue;
            }
            let swinging = swinging_bone(grown, bone_idx);
            let bone = &grown.bones[swinging];
            point.bone = swinging as u8;
            let out = point.position.distance(bone.pivot);
            point.swing = 0.03 * out / bone.stiffness.max(0.01).sqrt();
        }
    }
}

fn mark_leaves(mesh: &mut TreeMesh) {
    for piece in &mut mesh.parts {
        if piece.kind != PartKind::Leaves && piece.kind != PartKind::ShapedLeaves {
            continue;
        }
        for point in &mut piece.vertices {
            point.phase += LEAF_MARK;
        }
    }
}

struct Builder<'a> {
    skeleton: &'a Skeleton,
    species: &'a Species,
    detail: Detail,
    bare: bool,
    shaped: bool,
    detailed: bool,
    random: TreeRng,
    mesh: TreeMesh,
    children: Vec<i32>,
}

impl<'a> Builder<'a> {
    fn new(
        skeleton: &'a Skeleton,
        species: &'a Species,
        tree: &Instance,
        level: i32,
        share: f32,
        bare: bool,
        detailed: bool,
    ) -> Self {
        let mut children = vec![0_i32; skeleton.nodes.len()];
        for point in &skeleton.nodes {
            if point.parent >= 0 {
                children[point.parent as usize] += 1;
            }
        }
        Self {
            skeleton,
            species,
            detail: detail_of(level, share, bare),
            bare,
            shaped: detailed && level == 0,
            detailed,
            random: TreeRng::new(u64::from(tree.seed) ^ hash_text(&species.id) ^ 0x6d65_7368),
            mesh: TreeMesh {
                parts: Vec::new(),
                level,
            },
            children,
        }
    }

    fn build(mut self) -> TreeMesh {
        self.make_bark();
        if !self.bare {
            self.make_leaves();
        } else if self.detail.clumps {
            self.make_twig_haze();
        }
        self.make_flowers_and_fruits();
        self.mesh.parts.retain(|part| !part.indices.is_empty());
        self.mesh
    }

    fn part_index(&mut self, kind: PartKind, two_sided: bool) -> usize {
        if let Some(pos) = self.mesh.parts.iter().position(|part| part.kind == kind) {
            return pos;
        }
        self.mesh.parts.push(MeshPart {
            kind,
            two_sided,
            lit_as_crown: false,
            vertices: Vec::new(),
            indices: Vec::new(),
        });
        self.mesh.parts.len() - 1
    }

    fn add_vertex(part: &mut MeshPart, vertex: Vertex) -> u32 {
        part.vertices.push(vertex);
        (part.vertices.len() - 1) as u32
    }

    fn add_triangle(part: &mut MeshPart, a: u32, b: u32, c: u32) {
        part.indices.push(a);
        part.indices.push(b);
        part.indices.push(c);
    }
}

/// Builds the geometry of a tree at one level of detail (`0..LEVELS`).
///
/// `share` scales the leaf budget (`1.0` full tree, down to `0.05` for dense forests). `bare` omits leaves and emits
/// finer twigs (plus distant twig haze). `detailed` enables species-outlined near leaves and independent branch sway.
#[must_use]
pub fn build_mesh(
    skeleton: &Skeleton,
    species: &Species,
    tree: &Instance,
    level: i32,
    share: f32,
    bare: bool,
    detailed: bool,
) -> TreeMesh {
    let mut made = Builder::new(skeleton, species, tree, level, share, bare, detailed).build();
    if detailed {
        swing_branches(&mut made, skeleton);
        mark_leaves(&mut made);
    }
    made
}
