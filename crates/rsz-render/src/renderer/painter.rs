// SPDX-License-Identifier: MPL-2.0
//! Draws the lists of things made for a frame.

use crate::batches::{Batch, Way};
use crate::collect::Collector;
use crate::layouts::{OWN, VIEW};
use crate::pipelines::Pipelines;
use crate::resources::Resources;

/// Bytes between two views or places in the group [`VIEW`].
pub(crate) const PASS: usize = 256;

/// Everything it takes to draw the things of a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Painter<'a> {
    pub pipelines: &'a Pipelines,
    pub resources: &'a Resources,
    /// The lists of the frame.
    pub lists: &'a Collector,
    /// Corners and indices of a person.
    pub body: &'a [wgpu::Buffer; 2],
    /// The group [`VIEW`] with all views and places of the frame, [`PASS`] bytes from one to the next.
    pub passes: &'a wgpu::BindGroup,
}

impl<'a> Painter<'a> {
    /// Draws batches with a pipeline for each way. All groups the pipelines want but the material are bound already.
    pub fn batches(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        batches: &[Batch],
        pipeline: impl Fn(Way, bool) -> Option<&'a wgpu::RenderPipeline>,
    ) {
        let (mut last_way, mut last_material, mut last_model) = (None, None, None);
        for batch in batches {
            if last_way != Some((batch.way, batch.two_sided)) {
                let Some(pipeline) = pipeline(batch.way, batch.two_sided) else {
                    continue;
                };
                last_way = Some((batch.way, batch.two_sided));
                pass.set_pipeline(pipeline);
            }
            if last_material != Some(batch.material) {
                let slot = self.resources.materials.get(batch.material.index());
                let Some(group) = slot.and_then(|slot| slot.group.as_ref()) else {
                    continue;
                };
                last_material = Some(batch.material);
                pass.set_bind_group(OWN, group, &[]);
            }
            if last_model != Some(batch.model) {
                let buffers = if batch.way == Way::Person {
                    Some((&self.body[0], &self.body[1]))
                } else {
                    let slot = self.resources.models.get(batch.model as usize);
                    slot.and_then(|slot| slot.buffers())
                        .map(|buffers| (&buffers.vertices, &buffers.indices))
                };
                let Some((vertices, indices)) = buffers else {
                    continue;
                };
                last_model = Some(batch.model);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            }
            let indices = batch.first_index..batch.first_index + batch.index_count;
            pass.draw_indexed(indices, 0, batch.first..batch.first + batch.count);
        }
    }

    /// Binds the view or the place of the given number.
    pub fn view(&self, pass: &mut wgpu::RenderPass<'_>, number: u32) {
        pass.set_bind_group(VIEW, self.passes, &[number * PASS as u32]);
    }

    /// Draws what casts shadows into the map of the given number. The groups of the frame and
    /// the effects are bound already.
    pub fn casters(&self, pass: &mut wgpu::RenderPass<'_>, view: usize) {
        self.view(pass, view as u32);
        if let Some(batches) = self.lists.casters.get(view) {
            self.batches(pass, batches, |way, _| Some(self.pipelines.casting(way)));
        }
    }
}
