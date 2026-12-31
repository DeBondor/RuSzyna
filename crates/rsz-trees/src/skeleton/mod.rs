// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeskeleton.h, world/trees/treeskeleton.cpp
//! Procedural tree skeleton: stems, space colonisation or conifer whorls, twigs, radii, chains, and wind bones.

use rsz_core::glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::math::{TreeRng, hash_text};
use crate::species::{Growth, Species};

mod finish;
mod growth;
mod space;

use space::{Plan, plan_of};

/// Maximum number of wind bones generated for one tree.
pub const BONES_MOST: usize = 48;

/// Maximum number of skeleton nodes generated for one tree, regardless of profile values.
const NODES_MOST: usize = 20_000;

const TWO_PI: f32 = 2.0 * std::f32::consts::PI;

/// Where a tree grew up, which shapes its crown height and width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Form {
    /// Open ground: low, wide crown.
    #[default]
    Open,
    /// Forest edge: intermediate crown, shifted slightly aside.
    Edge,
    /// Inside a stand: high, narrow crown.
    Forest,
}

/// Parameters describing one individual tree instance.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Instance {
    /// Deterministic seed of this tree.
    pub seed: u32,
    /// Target height in metres.
    pub height: f32,
    /// Health in `0..=1`; below `1`, the crown thins and loses whole branches.
    pub vitality: f32,
    /// Growing environment affecting crown proportions.
    pub grown: Form,
    /// Whether the tree was repeatedly pollarded back to the trunk.
    pub pollarded: bool,
    /// Maximum allowed growth height in metres (e.g. under overhead wires); `0` means no limit.
    pub trim_height: f32,
}

impl Default for Instance {
    fn default() -> Self {
        Self {
            seed: 0,
            height: 15.0,
            vitality: 1.0,
            grown: Form::Open,
            pollarded: false,
            trim_height: 0.0,
        }
    }
}

impl Instance {
    /// Creates an instance from a species and maturity/age fraction in `0..=1` (sapling to full mature height).
    #[must_use]
    pub fn for_age(species: &Species, seed: u32, age: f32) -> Self {
        let maturity = age.clamp(0.0, 1.0);
        let height = species.height_min + (species.height_max - species.height_min) * maturity;
        Self {
            seed,
            height,
            ..Self::default()
        }
    }
}

/// A single point along a branch; the branch segment runs from `parent` to this node.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Node {
    /// Position in metres relative to the foot of the tree (`y` up).
    pub position: Vec3,
    /// Parent node index, or `-1` for the foot of a stem.
    pub parent: i32,
    /// Branch radius at this node, metres.
    pub radius: f32,
    /// Branch order: `0` for trunk, `1` for primary branches, `2` for secondary, etc.
    pub order: i32,
    /// Index of the [`Chain`] containing this node.
    pub chain: i32,
    /// Index of the [`Bone`] driving this node's wind motion.
    pub bone: i32,
    /// Dead branches carry no foliage.
    pub dead: bool,
}

/// A contiguous branch from its fork (or ground) to its tip.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chain {
    /// Node indices in order from base to tip.
    pub nodes: Vec<i32>,
    /// Parent node index where this branch attaches, or `-1` for a stem.
    pub attached: i32,
    /// Branch order (`0` for stems).
    pub order: i32,
    /// Dedicated wind bone index, or `-1` if moving with its parent branch.
    pub bone: i32,
}

/// A hierarchical wind bone: a trunk segment or major branch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bone {
    /// Parent bone index, or `-1` for a root bone.
    pub parent: i32,
    /// Pivot point in metres.
    pub pivot: Vec3,
    /// Tip point in metres.
    pub tip: Vec3,
    /// Branch radius at the pivot, metres.
    pub radius: f32,
    /// Relative stiffness derived from radius and species stiffness.
    pub stiffness: f32,
    /// `true` for a primary/secondary branch that swings independently in detailed mode.
    pub branch: bool,
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            parent: -1,
            pivot: Vec3::ZERO,
            tip: Vec3::ZERO,
            radius: 0.0,
            stiffness: 1.0,
            branch: false,
        }
    }
}

/// Complete skeleton of a generated tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skeleton {
    /// Branch nodes; every parent precedes its children.
    pub nodes: Vec<Node>,
    /// Contiguous branch chains.
    pub chains: Vec<Chain>,
    /// Wind bones (at most [`BONES_MOST`]).
    pub bones: Vec<Bone>,
    /// Minimum corner of the branch bounding box, metres.
    pub minimum: Vec3,
    /// Maximum corner of the branch bounding box, metres.
    pub maximum: Vec3,
}

struct Grower<'a> {
    species: &'a Species,
    tree: &'a Instance,
    plan: Plan,
    random: TreeRng,
    skeleton: Skeleton,
    reach: Vec<f32>,
    stem: Vec<bool>,
}

impl<'a> Grower<'a> {
    fn new(species: &'a Species, tree: &'a Instance) -> Self {
        Self {
            species,
            tree,
            plan: plan_of(species, tree),
            random: TreeRng::new(u64::from(tree.seed) ^ hash_text(&species.id)),
            skeleton: Skeleton::default(),
            reach: Vec::new(),
            stem: Vec::new(),
        }
    }

    fn grow(mut self) -> Skeleton {
        if self.species.kind == Growth::Whorls {
            self.grow_whorls();
        } else {
            self.grow_colonised();
        }
        self.add_twigs();
        self.smooth();
        self.set_radii();
        self.make_chains();
        self.mark_dead();
        self.make_bones();
        self.measure();
        self.skeleton
    }

    fn allowed(&self, position: Vec3) -> bool {
        if position.y < 0.05 {
            return false;
        }
        self.plan.trim <= 0.0 || position.y <= self.plan.trim
    }

    fn add(&mut self, position: Vec3, parent: i32) -> i32 {
        let dist = if parent < 0 {
            0.0
        } else {
            let p = parent as usize;
            self.reach[p] + position.distance(self.skeleton.nodes[p].position)
        };
        self.skeleton.nodes.push(Node {
            position,
            parent,
            ..Node::default()
        });
        self.reach.push(dist);
        self.stem.push(false);
        (self.skeleton.nodes.len() - 1) as i32
    }
}

/// Grows a deterministic tree skeleton from a species profile and instance parameters.
#[must_use]
pub fn grow(species: &Species, tree: &Instance) -> Skeleton {
    Grower::new(species, tree).grow()
}
