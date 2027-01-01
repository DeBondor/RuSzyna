// SPDX-License-Identifier: MPL-2.0
//! What stands still: houses, trees, tracks, the ground, the wires over the tracks. It is given once, in pieces some hundred metres
//! wide, so that most of it is left out with one look.

use glam::DVec3;

use crate::buffers::filled;
use crate::frame::{Instance, Wire};
use crate::gpu::Gpu;
use crate::ids::{ModelId, SectionId};
use crate::resources::Resources;

/// How a wire is kept on the card: its ends from the origin of the section.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct WireData {
    from_thickness: [f32; 4],
    to_nearest: [f32; 4],
    colour: [f32; 4],
}

impl WireData {
    pub(crate) const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
        wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];

    /// A wire as seen from `origin`. `None` for one with broken numbers.
    pub fn new(wire: &Wire, origin: DVec3) -> Option<Self> {
        let (from, to) = ((wire.from - origin).as_vec3(), (wire.to - origin).as_vec3());
        let sound =
            from.is_finite() && to.is_finite() && wire.thickness.is_finite() && wire.colour.is_finite();
        sound.then(|| Self {
            from_thickness: from.extend(wire.thickness.max(0.0)).to_array(),
            to_nearest: to.extend(wire.nearest.max(0.0)).to_array(),
            colour: wire.colour.extend(wire.casts as u8 as f32).to_array(),
        })
    }
}

/// A piece of the scenery.
#[derive(Debug)]
pub(crate) struct Section {
    pub origin: DVec3,
    pub instances: Vec<Instance>,
    pub wires: Option<wgpu::Buffer>,
    pub wire_count: u32,
    /// A ball around the places of the instances and the ends of the wires.
    radius: f32,
    /// How far the models reach out of that ball, and how far away the last of them is seen.
    reach: f32,
    pub farthest: f32,
    settled: bool,
    /// Its things only stand for now: [`Scenery::add_changing`].
    pub changing: bool,
}

impl Section {
    /// Radius of a ball around all of it.
    pub fn ball(&self) -> f32 {
        self.radius + self.reach
    }

    /// Looks again at the models which were not there before.
    pub fn settle(&mut self, resources: &Resources) {
        if self.settled {
            return;
        }
        self.settled = true;
        self.reach = 0.0;
        self.farthest = 0.0;
        // models follow each other
        let mut last: Option<(ModelId, Option<[f32; 3]>)> = None;
        for instance in &self.instances {
            let known = match last {
                Some((model, known)) if model == instance.model => known,
                _ => {
                    let slot = resources.models.get(instance.model.index());
                    let known = slot.filter(|slot| slot.known).map(|slot| {
                        let (centre, radius) = slot.model.ball();
                        // the wind takes a tree of any scale as far
                        let sway = slot.model.tree.as_ref().map_or(0.0, |tree| tree.reach);
                        // as much as the collector adds for a model moved by textures
                        let margin = if slot.model.moves { 1.3 } else { 1.0 };
                        [centre.length() + radius * margin, sway, slot.model.farthest]
                    });
                    last = Some((instance.model, known));
                    known
                }
            };
            let axes = [
                instance.transform.x_axis,
                instance.transform.y_axis,
                instance.transform.z_axis,
            ];
            let scale = axes
                .iter()
                .map(|axis| axis.truncate().length())
                .fold(0.0, f64::max) as f32;
            match known {
                Some([radius, sway, farthest]) => {
                    self.reach = self.reach.max(radius * scale + sway);
                    self.farthest = self.farthest.max(farthest);
                }
                None => {
                    self.settled = false;
                    // most things are not larger
                    self.reach = self.reach.max(50.0);
                    self.farthest = f32::INFINITY;
                }
            }
        }
        if self.wire_count > 0 {
            self.farthest = f32::INFINITY;
        }
    }
}

/// All that stands still.
#[derive(Debug, Default)]
pub struct Scenery {
    sections: Vec<Option<Section>>,
    free: Vec<u32>,
    /// Counts what came and went of what lasts.
    pub(crate) changes: u64,
}

impl Scenery {
    /// Adds a piece: best a square of some hundred metres. The instances must not move; their `id` is not looked at.
    pub fn add(&mut self, gpu: &Gpu, instances: Vec<Instance>, wires: &[Wire]) -> SectionId {
        self.changes += 1;
        self.put(gpu, instances, wires, false)
    }

    /// Adds things which stand as they are for now, but may change: lamps, clocks. They look as they do among those of a [`Frame`], and are
    /// only sent once: they make no place dark and keep no snow away, for that is worked out from what stays as it is.
    ///
    /// [`Frame`]: crate::Frame
    pub fn add_changing(&mut self, gpu: &Gpu, instances: Vec<Instance>) -> SectionId {
        self.put(gpu, instances, &[], true)
    }

    fn put(&mut self, gpu: &Gpu, mut instances: Vec<Instance>, wires: &[Wire], changing: bool) -> SectionId {
        instances.retain(|instance| instance.transform.is_finite());
        // the same models are drawn together, and lying together they are faster to go through
        instances.sort_by_key(|instance| instance.model);
        let places = || {
            let ends = wires.iter().flat_map(|wire| [wire.from, wire.to]);
            instances
                .iter()
                .map(|instance| instance.transform.w_axis.truncate())
                .chain(ends)
                .filter(|p| p.is_finite())
        };
        let low = places().fold(DVec3::INFINITY, DVec3::min);
        let high = places().fold(DVec3::NEG_INFINITY, DVec3::max);
        let origin = if low.is_finite() {
            (low + high) * 0.5
        } else {
            DVec3::ZERO
        };
        let radius = places().map(|place| place.distance(origin)).fold(0.0, f64::max) as f32;
        let data: Vec<_> = wires
            .iter()
            .filter_map(|wire| WireData::new(wire, origin))
            .collect();
        let contents: &[u8] = bytemuck::cast_slice(&data);
        let buffer = (!data.is_empty()).then(|| filled(gpu, "wires", wgpu::BufferUsages::VERTEX, contents));
        let section = Section {
            origin,
            instances,
            wires: buffer,
            wire_count: data.len() as u32,
            radius,
            reach: 0.0,
            farthest: f32::INFINITY,
            settled: false,
            changing,
        };
        let place = self.free.pop().unwrap_or(self.sections.len() as u32);
        match self.sections.get_mut(place as usize) {
            Some(slot) => *slot = Some(section),
            None => self.sections.push(Some(section)),
        }
        SectionId(place)
    }

    /// Takes a piece away.
    pub fn remove(&mut self, id: SectionId) {
        if let Some(slot) = self.sections.get_mut(id.index())
            && let Some(section) = slot.take()
        {
            self.changes += u64::from(!section.changing);
            self.free.push(id.0);
        }
    }

    /// Takes everything away.
    pub fn clear(&mut self) {
        *self = Self {
            changes: self.changes + 1,
            ..Self::default()
        };
    }

    /// How many pieces there are.
    pub fn len(&self) -> usize {
        self.sections.len() - self.free.len()
    }

    /// Whether there is nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn settle(&mut self, resources: &Resources) {
        // models come one by one: it is enough to look now and then
        let turn = resources.frame() % 8;
        for (index, section) in self.sections.iter_mut().enumerate() {
            if let Some(section) = section
                && (index as u64 % 8 == turn || section.reach == 0.0)
            {
                section.settle(resources);
            }
        }
    }

    pub(crate) fn sections(&self) -> impl Iterator<Item = &Section> {
        self.sections.iter().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wire_is_kept_exactly_far_from_the_origin() {
        let origin = DVec3::new(90_000.0, 0.0, -70_000.0);
        let wire = Wire {
            from: origin + DVec3::new(0.001, 5.0, 0.0),
            to: origin + DVec3::X,
            ..Wire::default()
        };
        let data = WireData::new(&wire, origin).expect("a sound wire");
        assert!((data.from_thickness[0] - 0.001).abs() < 1e-6);
        assert!(
            WireData::new(
                &Wire {
                    to: DVec3::NAN,
                    ..wire
                },
                origin
            )
            .is_none()
        );
    }
}
