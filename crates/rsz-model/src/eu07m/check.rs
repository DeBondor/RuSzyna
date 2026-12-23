// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/eu07m/eu07m_io.cpp (validator), model/eu07m/eu07m_store.cpp
//! Whether what the records of a file refer to is there.

use std::cell::Cell;
use std::collections::HashSet;
use std::ops::Range;

use super::Contents;
use super::components::{Component, Fault};
use super::format::*;

/// How much a file may make the program go through in all. Many records can refer to the same vertices or the same text, so a
/// short file could claim any amount of work.
pub(super) struct Budget {
    elements: Cell<u64>,
    text: Cell<u64>,
}

impl Budget {
    pub fn new() -> Self {
        Self {
            elements: Cell::new(1 << 28),
            text: Cell::new(1 << 26),
        }
    }

    /// Whether there is enough left for so many vertices, indices, keys or bytes of components.
    pub fn elements(&self, count: impl Into<u64>) -> bool {
        Self::spend(&self.elements, count.into())
    }

    /// Whether there is enough left for so many bytes of texts.
    pub fn text(&self, count: usize) -> bool {
        Self::spend(&self.text, count as u64)
    }

    fn spend(left: &Cell<u64>, count: u64) -> bool {
        let rest = left.get().checked_sub(count);
        left.set(rest.unwrap_or(0));
        rest.is_some()
    }
}

/// The part of a table from `first` on, `None` if it isn't all there.
fn part<T>(table: &[T], first: u32, count: impl Into<u64>) -> Option<&[T]> {
    let end = u64::from(first) + count.into();
    table.get(first as usize..usize::try_from(end).ok()?)
}

fn in_table<T>(table: &[T], id: i32) -> bool {
    id == -1 || usize::try_from(id).is_ok_and(|id| id < table.len())
}

struct Check<'c> {
    contents: &'c Contents,
    /// The vertices and the indices are there to check against.
    streams: bool,
    limit: usize,
    faults: Vec<String>,
    budget: Budget,
}

impl Contents {
    /// See [`Contents::faults`]; without the vertices and the indices it checks what it can.
    pub(super) fn check<'s>(&'s self, limit: usize, streams: bool) -> Vec<String> {
        let mut check = Check {
            contents: self,
            streams,
            limit,
            faults: Vec::new(),
            budget: Budget::new(),
        };
        let parts: [fn(&mut Check<'s>); 11] = [
            Check::nodes,
            Check::streams,
            Check::meshes,
            Check::materials,
            Check::skins,
            Check::primitives,
            Check::vertex_groups,
            Check::components,
            Check::tables,
            Check::clips,
            Check::references,
        ];
        for part in parts {
            if !check.full() {
                part(&mut check);
            }
        }
        check.faults
    }

    pub(super) fn has_string(&self, id: u32) -> bool {
        id == NONE || (id as usize) < self.strings.len()
    }
}

/// Numbered records, until there are enough faults.
macro_rules! each {
    ($self:ident, $contents:ident, $table:ident, |$at:ident, $record:ident| $body:block) => {
        let $contents = $self.contents;
        for ($at, $record) in $contents.$table.iter().enumerate() {
            if $self.full() {
                return;
            }
            $body
        }
    };
}

impl Check<'_> {
    fn full(&self) -> bool {
        self.faults.len() >= self.limit
    }

    fn fault(&mut self, what: String) {
        if !self.full() {
            self.faults.push(what);
        }
    }

    fn spend(&mut self, count: impl Into<u64>, what: &str, at: usize) -> bool {
        let enough = self.budget.elements(count);
        if !enough {
            self.fault(format!("{what} {at} is one of too many which use the same data"));
        }
        enough
    }

    fn nodes(&mut self) {
        let matrices: HashSet<u32> = self.contents.matrices.iter().map(|matrix| matrix.node).collect();
        // the nodes whose subtrees hold the one looked at
        let mut open: Vec<usize> = Vec::new();
        each!(self, contents, nodes, |at, node| {
            self.node(at, node, matrices.contains(&(at as u32)));
            while open
                .last()
                .is_some_and(|holder| contents.nodes[*holder].subtree_end as usize <= at)
            {
                open.pop();
            }
            let holder = open.last().map_or(-1, |holder| *holder as i64);
            if i64::from(node.parent) != holder {
                let parent = node.parent;
                self.fault(format!(
                    "node {at} has parent {parent}, but lies in the subtree of node {holder}"
                ));
            }
            open.push(at);
        });
        each!(self, contents, matrices, |_at, matrix| {
            if matrix.node as usize >= contents.nodes.len() {
                let node = matrix.node;
                self.fault(format!(
                    "a matrix in XFRM belongs to node {node}, which isn't there"
                ));
            }
        });
    }

    fn node(&mut self, at: usize, node: &NodeRecord, has_matrix: bool) {
        let nodes = &self.contents.nodes;
        if !self.contents.has_string(node.name) {
            self.fault(format!("node {at} has a name out of range"));
        }
        let parent = usize::try_from(node.parent).ok().filter(|parent| *parent < at);
        if node.parent != -1 && parent.is_none() {
            let parent = node.parent;
            self.fault(format!("node {at} has parent {parent}, which isn't before it"));
        }
        let end = node.subtree_end;
        if end as usize <= at || end as usize > nodes.len() {
            self.fault(format!("node {at} ends its subtree at {end}"));
        }
        if parent.is_some_and(|parent| end > nodes[parent].subtree_end) {
            self.fault(format!("node {at} reaches past the subtree of its parent"));
        }
        if !in_table(&self.contents.meshes, node.mesh) {
            self.fault(format!("node {at} has mesh {} out of range", node.mesh));
        }
        if node.flags & node_flag::MATRIX != 0 {
            if !has_matrix {
                self.fault(format!("node {at} has no matrix in XFRM"));
            }
            if node.flags & node_flag::NO_TRANSFORM != 0 {
                self.fault(format!("node {at} has a matrix in XFRM and no transform at once"));
            }
        }
        let range = [node.component_first, node.component_count];
        self.component_range(range, target::NODE, at, "node");
    }

    /// The components of a node or of a vertex group lie together, and are its own.
    fn component_range(&mut self, [first, count]: [u32; 2], kind: u8, at: usize, what: &str) {
        let Some(components) = part(&self.contents.components, first, count) else {
            return self.fault(format!("{what} {at} has components out of range"));
        };
        let own =
            |component: &ComponentRecord| (component.target_kind, component.target as usize) == (kind, at);
        if let Some(other) = components.iter().position(|component| !own(component)) {
            let other = first as usize + other;
            self.fault(format!(
                "{what} {at} lists component {other}, which belongs to something else"
            ));
        }
    }

    fn streams(&mut self) {
        if !self.streams {
            return;
        }
        let contents = self.contents;
        let count = contents.positions.len();
        let lengths = [
            (section::ATTRIBUTES, contents.attributes.len(), true),
            (section::WEIGHTS, contents.weights.len(), false),
            (section::WIDE_WEIGHTS, contents.wide_weights.len(), false),
            (section::USER_DATA, contents.user_data.len(), false),
            (section::BINDINGS, contents.bindings.len(), false),
        ];
        for (stream, length, needed) in lengths {
            if length != count && (needed || length != 0) {
                self.fault(format!("{stream} has {length} vertices, VPOS {count}"));
            }
        }
        if !contents.weights.is_empty() && !contents.wide_weights.is_empty() {
            self.fault("the model has both VSKN and VSKW".into());
        }
    }

    fn meshes(&mut self) {
        each!(self, contents, meshes, |at, mesh| {
            if part(&contents.primitives, mesh.primitive_first, mesh.primitive_count).is_none() {
                self.fault(format!("mesh {at} has primitives out of range"));
            }
            if !in_table(&contents.skins, mesh.skin) {
                self.fault(format!("mesh {at} has skin {} out of range", mesh.skin));
            }
        });
    }

    fn materials(&mut self) {
        each!(self, contents, materials, |at, material| {
            if !contents.has_string(material.name) || !(-4..=0).contains(&material.replaceable) {
                self.fault(format!("material {at} has a name or a skin out of range"));
            }
        });
    }

    fn skins(&mut self) {
        each!(self, contents, skins, |at, skin| {
            if part(&contents.joints, skin.joint_first, skin.joint_count).is_none() {
                self.fault(format!("skin {at} has joints out of range"));
            } else if !self.spend(skin.joint_count, "skin", at) {
                return;
            }
            if !in_table(&contents.nodes, skin.root) {
                self.fault(format!("skin {at} has root {} out of range", skin.root));
            }
            if !contents.weights.is_empty() && skin.joint_count > 256 {
                let count = skin.joint_count;
                self.fault(format!("skin {at} has {count} joints, VSKN can address 256"));
            }
        });
        each!(self, contents, joints, |_at, joint| {
            if joint.node as usize >= contents.nodes.len() {
                self.fault(format!("a joint is node {}, which isn't there", joint.node));
            }
        });
    }

    fn primitives(&mut self) {
        each!(self, contents, primitives, |at, primitive| {
            self.primitive(at, primitive);
        });
    }

    fn primitive(&mut self, at: usize, primitive: &PrimitiveRecord) {
        let contents = self.contents;
        let vertices = part(&contents.positions, primitive.base_vertex, primitive.vertex_count);
        if self.streams {
            if vertices.is_none() {
                return self.fault(format!("primitive {at} has vertices out of range"));
            }
            let size = u64::from(primitive.vertex_count) + u64::from(primitive.index_count);
            if !self.spend(size, "primitive", at) {
                return;
            }
        }
        if primitive.flags & primitive_flag::TOPOLOGY > topology::TRIANGLE_FAN {
            self.fault(format!("primitive {at} has an unknown topology"));
        }
        if primitive.node as usize >= contents.nodes.len() {
            let node = primitive.node;
            self.fault(format!(
                "primitive {at} belongs to node {node}, which isn't there"
            ));
        }
        if primitive.material != NONE && primitive.material as usize >= contents.materials.len() {
            let material = primitive.material;
            self.fault(format!("primitive {at} has material {material} out of range"));
        }
        if primitive.is_indexed() {
            if self.streams {
                self.indices(at, primitive);
            }
        } else if u64::from(primitive.first_index) + u64::from(primitive.index_count)
            > u64::from(primitive.vertex_count)
        {
            self.fault(format!("primitive {at} draws vertices past its own"));
        }
        if !in_table(&contents.skins, primitive.skin) {
            return self.fault(format!("primitive {at} has skin {} out of range", primitive.skin));
        }
        if !self.streams {
            return;
        }
        let joints = usize::try_from(primitive.skin).ok();
        let joints = joints.map(|skin| contents.skins[skin].joint_count);
        let (first, count) = (primitive.base_vertex, primitive.vertex_count);
        let bindings = part(&contents.bindings, first, count);
        if primitive.flags & primitive_flag::RIGID_JOINTS != 0 {
            match (joints, bindings) {
                (None, _) => self.fault(format!(
                    "primitive {at} follows joints, and has no skin naming them"
                )),
                (_, None) => self.fault(format!(
                    "primitive {at} follows joints, and the model has no VBND for its vertices"
                )),
                (Some(joints), Some(vertices)) => {
                    if vertices.iter().any(|vertex| u32::from(vertex.joint) >= joints) {
                        self.fault(format!(
                            "primitive {at} has a vertex bound to a joint its skin doesn't have"
                        ));
                    }
                }
            }
        } else if let Some(joints) = joints {
            let narrow = part(&contents.weights, first, count);
            let narrow = narrow.map(|weights| {
                weights
                    .iter()
                    .position(|w| w.joints.iter().any(|j| u32::from(*j) >= joints))
            });
            let wide = part(&contents.wide_weights, first, count);
            let wide = wide.map(|weights| {
                weights
                    .iter()
                    .position(|w| w.joints.iter().any(|j| u32::from(*j) >= joints))
            });
            match narrow.or(wide) {
                Some(None) => {}
                Some(Some(vertex)) => {
                    let vertex = first as usize + vertex;
                    self.fault(format!(
                        "primitive {at} has vertex {vertex} bound to a joint its skin doesn't have"
                    ));
                }
                None => self.fault(format!(
                    "primitive {at} is skinned, and the model has no weights for its vertices"
                )),
            }
        }
        if primitive.flags & primitive_flag::LIGHT_SLOTS != 0 {
            match bindings {
                None => self.fault(format!(
                    "primitive {at} uses light slots, and the model has no VBND for its vertices"
                )),
                Some(vertices) if vertices.iter().any(|vertex| vertex.role > 2) => {
                    self.fault(format!(
                        "primitive {at} has a vertex with an unknown light slot role"
                    ));
                }
                Some(_) => {}
            }
        }
    }

    fn indices(&mut self, at: usize, primitive: &PrimitiveRecord) {
        let count = primitive.vertex_count;
        let (first, length) = (primitive.first_index, primitive.index_count);
        let past = if primitive.index_size() == 4 {
            let indices = part(&self.contents.indices32, first, length);
            indices.map(|indices| indices.iter().copied().find(|index| *index >= count))
        } else {
            let indices = part(&self.contents.indices16, first, length);
            indices.map(|indices| {
                indices
                    .iter()
                    .map(|index| u32::from(*index))
                    .find(|index| *index >= count)
            })
        };
        match past {
            None => self.fault(format!("primitive {at} has indices out of range")),
            Some(None) => {}
            Some(Some(index)) => {
                self.fault(format!(
                    "primitive {at} has index {index} past its {count} vertices"
                ));
            }
        }
    }

    fn vertex_groups(&mut self) {
        each!(self, contents, vertex_groups, |at, group| {
            let ranges = group.flags & group_flag::RANGES != 0;
            let count = u64::from(group.item_count) * if ranges { 2 } else { 1 };
            let items = part(&contents.group_items, group.item_first, count);
            let items = items
                .filter(|_| (group.mesh as usize) < contents.meshes.len() && contents.has_string(group.name));
            let Some(items) = items else {
                self.fault(format!(
                    "vertex group {at} has its mesh, name or items out of range"
                ));
                continue;
            };
            if !self.spend(count, "vertex group", at) {
                return;
            }
            if group.flags & group_flag::WEIGHTED != 0
                && part(&contents.group_weights, group.item_first, count).is_none()
            {
                self.fault(format!("vertex group {at} has weights out of range"));
            }
            let available = contents.positions.len() as u64;
            let past = match ranges {
                true => {
                    let ranges = items.as_chunks::<2>().0;
                    ranges
                        .iter()
                        .any(|[first, count]| u64::from(*first) + u64::from(*count) > available)
                }
                false => items.iter().any(|vertex| u64::from(*vertex) >= available),
            };
            if self.streams && past {
                self.fault(format!("vertex group {at} has vertices out of range"));
            }
            let range = [group.component_first, group.component_count];
            self.component_range(range, target::VERTEX_GROUP, at, "vertex group");
        });
    }

    fn components(&mut self) {
        each!(self, contents, components, |at, component| {
            let data = part(
                &contents.component_data,
                component.data_offset,
                component.data_size,
            );
            if data.is_none() || !component.data_offset.is_multiple_of(4) {
                self.fault(format!("component {at} has its data out of range"));
                continue;
            }
            if !self.spend(component.data_size, "component", at) {
                return;
            }
            let table = match component.target_kind {
                target::MODEL => 1,
                target::NODE => contents.nodes.len(),
                target::MESH => contents.meshes.len(),
                target::VERTEX_GROUP => contents.vertex_groups.len(),
                _ => 0,
            };
            let kind = component.kind;
            if component.target as usize >= table {
                self.fault(format!(
                    "component {at} ({kind}) belongs to something which isn't there"
                ));
            } else if let Err(Fault) = Component::read(contents, component, &self.budget) {
                self.fault(format!(
                    "component {at} ({kind}) has data which don't hold together"
                ));
            }
        });
    }

    fn tables(&mut self) {
        let contents = self.contents;
        let (bounds, nodes) = (contents.bounds.len(), contents.nodes.len());
        if bounds != 0 && bounds != nodes + 1 {
            self.fault(format!("BNDS has {bounds} records for {nodes} nodes"));
        }
        let index = &contents.name_index;
        if index.iter().any(|entry| entry.node as usize >= nodes)
            || !index.is_sorted_by_key(|entry| entry.hash)
        {
            self.fault("the name index is out of order or out of range".into());
        }
        let known = |edit: &EditRecord| contents.has_string(edit.source) && contents.has_string(edit.tool);
        if !contents.edit.iter().all(known) {
            self.fault("EDIT has a string out of range".into());
        }
    }

    fn clips(&mut self) {
        each!(self, contents, clips, |at, clip| {
            if !contents.has_string(clip.name) {
                self.fault(format!("clip {at} has a name out of range"));
            }
            if part(&contents.tracks, clip.track_first, clip.track_count).is_none() {
                self.fault(format!("clip {at} has tracks out of range"));
            }
            if !(clip.duration.is_finite() && clip.duration >= 0.0) {
                self.fault(format!("clip {at} has duration {}", clip.duration));
            }
        });
        each!(self, contents, tracks, |at, track| {
            if track.node as usize >= contents.nodes.len() {
                self.fault(format!("track {at} has node {} out of range", track.node));
            }
            if let Err(what) = self.track(track) {
                self.fault(format!("track {at} {what}"));
            }
            if !self.spend(track.key_count, "track", at) {
                return;
            }
        });
    }

    fn track(&self, track: &TrackRecord) -> Result<(), &'static str> {
        let contents = self.contents;
        let (rotation, cubic) = (track.path == 1, track.interpolation == 2);
        if track.path > 2 || track.interpolation > 2 {
            return Err("has an unknown path or interpolation");
        }
        if track.key_count == 0 {
            return Err("has no keys");
        }
        if rotation && cubic {
            return Err("is a cubic rotation, which only vectors can be");
        }
        let times = part(&contents.key_times, track.time_first, track.key_count);
        let times = times.ok_or("has times out of range")?;
        if rotation {
            let values = part(&contents.key_rotations, track.value_first, track.key_count);
            if values
                .ok_or("has values out of range")?
                .iter()
                .any(|value| value.largest > 3)
            {
                return Err("has a rotation with no largest component");
            }
        } else {
            let count = u64::from(track.key_count) * if cubic { 3 } else { 1 };
            let values = part(&contents.key_vectors, track.value_first, count);
            if values
                .ok_or("has values out of range")?
                .as_flattened()
                .iter()
                .any(|value| !value.is_finite())
            {
                return Err("has a value which isn't a number");
            }
        }
        if !times.iter().all(|time| time.is_finite() && *time >= 0.0) || !times.is_sorted() {
            return Err("has times which aren't numbers from 0 up");
        }
        Ok(())
    }

    /// A primitive whose geometry is in the store has the counts of its reference, and its vertices and indices to itself.
    fn references(&mut self) {
        let contents = self.contents;
        if contents.references.is_empty() {
            return;
        }
        let vertices = |primitive: &PrimitiveRecord| {
            let first = u64::from(primitive.base_vertex);
            first..first + u64::from(primitive.vertex_count)
        };
        let indices = |primitive: &PrimitiveRecord| {
            let first = u64::from(primitive.first_index);
            first..first + u64::from(primitive.index_count)
        };
        let mut shared = HashSet::new();
        if self.streams {
            find_shared(&mut shared, contents.primitives.iter().map(vertices));
            for size in [2, 4] {
                let of_size = |primitive: &PrimitiveRecord| match primitive.index_size() == size {
                    true => indices(primitive),
                    false => 0..0,
                };
                find_shared(&mut shared, contents.primitives.iter().map(of_size));
            }
        }
        each!(self, contents, references, |_at, reference| {
            let number = reference.primitive;
            let Some(primitive) = contents.primitives.get(number as usize) else {
                self.fault(format!(
                    "a geometry reference names primitive {number}, which the model hasn't"
                ));
                continue;
            };
            let indices = if primitive.is_indexed() {
                primitive.index_count
            } else {
                0
            };
            if [reference.vertex_count, reference.index_count] != [primitive.vertex_count, indices] {
                self.fault(format!(
                    "the geometry reference of primitive {number} has other counts than the primitive"
                ));
            } else if self.streams && (primitive.vertex_count == 0 || shared.contains(&(number as usize))) {
                self.fault(format!(
                    "primitive {number} is in the geometry store, and shares its vertices or indices with another one"
                ));
            }
        });
    }
}

/// Adds the numbers of the ranges which have something in common with another one.
fn find_shared(shared: &mut HashSet<usize>, ranges: impl Iterator<Item = Range<u64>>) {
    let mut ranges: Vec<_> = ranges
        .enumerate()
        .filter(|(_, range)| !range.is_empty())
        .collect();
    ranges.sort_by_key(|(_, range)| range.start);
    let mut reached = 0;
    for (at, (number, range)) in ranges.iter().enumerate() {
        let next = ranges.get(at + 1).map(|(_, next)| next.start);
        if range.start < reached || next.is_some_and(|next| next < range.end) {
            shared.insert(*number);
        }
        reached = reached.max(range.end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_ranges_are_found_wherever_they_begin() {
        let ranges = [0..10, 20..30, 5..6, 30..40, 25..26, 50..50, 100..101, 100..101];
        let mut shared = HashSet::new();
        find_shared(&mut shared, ranges.into_iter());
        let mut shared: Vec<_> = shared.into_iter().collect();
        shared.sort_unstable();
        assert_eq!(shared, [0, 1, 2, 4, 6, 7]);
    }

    #[test]
    fn budget_runs_out() {
        let budget = Budget::new();
        assert!(budget.elements(1_u32 << 27));
        assert!(!budget.elements(1_u32 << 28));
        assert!(!budget.elements(1_u32));
        assert!(budget.text(10));
    }
}
