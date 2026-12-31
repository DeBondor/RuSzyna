// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_build.cpp (compute_bounds)
//! What a file has beside the finest shape of a model: its sizes, its coarser levels of detail, and its vertices with a name.

use std::ops::Range;

use rsz_core::glam::{Mat4, Vec3};

use super::Contents;
use super::format::{BoundsRecord, group_flag};
use crate::bounds::Aabb;
use crate::model::{Submodel, SubmodelId};

/// How large something is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    /// The box around it.
    pub bounds: Aabb,
    /// How far its farthest vertex is from the middle of the box.
    pub radius: f32,
}

/// A shape of a submodel for the distance.
#[derive(Clone, Debug, PartialEq)]
pub struct Level {
    /// Whose shape it is. It stands where that stands, and is drawn in place of its mesh and of those without a name which hang on it.
    pub of: SubmodelId,
    /// How coarse it is: 1 is the first after the finest. A submodel may have several shapes of one level.
    pub level: u8,
    /// The shape with its look. It hangs on nothing.
    pub submodel: Submodel,
}

/// Vertices with a name.
#[derive(Clone, Debug, PartialEq)]
pub struct VertexGroup {
    /// The name.
    pub name: String,
    /// The mesh they are of, by its number in the file, as [`Target::Mesh`](super::Target::Mesh) has it.
    pub mesh: u32,
    /// Which vertices of it.
    pub vertices: Vec<Range<u32>>,
    /// How much each of the ranges belongs to the group, 0 to 255, if the file says so.
    pub weights: Option<Vec<u8>>,
}

/// What a file has beside the finest shape of a model. Models of the older formats have none of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// Of each node of the file, which are the first submodels, what it shows itself, in its own frame. None for one without a mesh.
    pub sizes: Vec<Option<Size>>,
    /// Of the whole model, at rest.
    pub whole: Option<Size>,
    /// The coarser shapes, by the submodels they are of.
    pub levels: Vec<Level>,
    /// The vertices with a name.
    pub groups: Vec<VertexGroup>,
}

impl Details {
    /// The shapes to draw in place of a submodel: those of the coarsest level which isn't coarser than `wanted`. None: its own mesh.
    pub fn shapes_of(&self, id: SubmodelId, wanted: u8) -> impl Iterator<Item = &Submodel> {
        let own = move |level: &&Level| level.of == id && level.level <= wanted;
        let coarsest = self.levels.iter().filter(own).map(|level| level.level).max();
        let levels = self.levels.iter().filter(own);
        levels
            .filter(move |level| Some(level.level) == coarsest)
            .map(|level| &level.submodel)
    }

    /// The vertices of a name, in any case.
    pub fn group(&self, name: &str) -> Option<&VertexGroup> {
        self.groups
            .iter()
            .find(|group| group.name.eq_ignore_ascii_case(name))
    }

    /// Those of a file, but for the levels. `transforms` has the nodes at rest in the frame of the model.
    pub(super) fn of(contents: &Contents, transforms: &[Mat4]) -> Self {
        let nodes = contents.nodes.len();
        let mut details = Self::default();
        match contents.bounds.split_last() {
            Some((whole, sizes)) if sizes.len() == nodes => {
                details.sizes = sizes.iter().map(size_of_record).collect();
                details.whole = size_of_record(whole);
            }
            _ => details.measure(contents, transforms),
        }
        details
    }

    /// Works the sizes out as the original does when it writes a file.
    fn measure(&mut self, contents: &Contents, transforms: &[Mat4]) {
        let mut boxes: Vec<Option<Aabb>> = vec![None; contents.nodes.len()];
        let mut radii = vec![0.0_f32; contents.nodes.len()];
        let vertices = || {
            let own = contents.primitives.iter().filter_map(|primitive| {
                let from = primitive.base_vertex as usize;
                let part = contents
                    .positions
                    .get(from..from + primitive.vertex_count as usize)?;
                Some((primitive.node as usize, part))
            });
            own.filter(|(node, _)| *node < contents.nodes.len())
        };
        let points = |part: &'_ [[f32; 3]]| {
            part.iter()
                .map(|at| Vec3::from(*at))
                .filter(|at| at.is_finite())
                .collect::<Vec<_>>()
        };
        for (node, part) in vertices() {
            let own = Aabb::around(points(part));
            boxes[node] = match (boxes[node], own) {
                (Some(before), Some(own)) => Some(before.union(own)),
                (before, own) => before.or(own),
            };
        }
        for (node, part) in vertices() {
            if let Some(bounds) = &boxes[node] {
                let centre = bounds.centre();
                radii[node] = points(part)
                    .iter()
                    .fold(radii[node], |most, at| most.max(at.distance(centre)));
            }
        }
        let whole = boxes
            .iter()
            .zip(transforms)
            .filter_map(|(bounds, at)| Some(bounds.as_ref()?.transformed(at)));
        self.whole = whole.reduce(Aabb::union).map(|bounds| Size {
            bounds,
            radius: bounds.max.distance(bounds.centre()),
        });
        let sizes = boxes.into_iter().zip(radii);
        self.sizes = sizes
            .map(|(bounds, radius)| bounds.map(|bounds| Size { bounds, radius }))
            .collect();
    }
}

/// All zeroes stand for nothing.
fn size_of_record(record: &BoundsRecord) -> Option<Size> {
    let (min, max, radius) = (Vec3::from(record.min), Vec3::from(record.max), record.sphere[3]);
    let sound = min.is_finite() && max.is_finite() && radius.is_finite() && min.cmple(max).all();
    (sound && *record != BoundsRecord::default()).then_some(Size {
        bounds: Aabb { min, max },
        radius,
    })
}

/// The vertices of each group and their weights, by the numbers of the groups.
pub(super) fn vertices_of(contents: &Contents, group: usize) -> (Vec<Range<u32>>, Option<Vec<u8>>) {
    let Some(record) = contents.vertex_groups.get(group) else {
        return Default::default();
    };
    let (first, count) = (record.item_first as usize, record.item_count as usize);
    let of_ranges = record.flags & group_flag::RANGES != 0;
    let items = contents.group_items.get(first..).unwrap_or_default();
    let ranges = if of_ranges {
        let (pairs, _) = items.as_chunks::<2>();
        let pairs = pairs.iter().take(count);
        pairs
            .map(|[from, many]| *from..from.saturating_add(*many))
            .collect()
    } else {
        items
            .iter()
            .take(count)
            .map(|at| *at..at.saturating_add(1))
            .collect()
    };
    let weights = contents.group_weights.get(first..first.saturating_add(count));
    let weights = weights.filter(|_| record.flags & group_flag::WEIGHTED != 0);
    (ranges, weights.map(<[u8]>::to_vec))
}
